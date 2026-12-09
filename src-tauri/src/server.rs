use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::{mpsc, oneshot, watch, Mutex, RwLock};
use uuid::Uuid;

use crate::capture::{list_monitors, CaptureBuffers, MonitorCapturer};
use crate::config::{current_os_name, AppConfig};
use crate::input::{read_clipboard_text, write_clipboard_text, InputCommand, InputController};
use crate::local_relay::LocalFrameRelay;
use crate::protocol::{
    encode_video_frame, now_ms, ActiveHostSession, ActiveMirrorSession, ClientMsg, DeviceHttpInfo,
    IncomingControlRequest, ServerMsg, APP_VERSION,
};

#[derive(Clone)]
pub struct HostServerState {
    pub app: AppHandle,
    pub config: Arc<RwLock<AppConfig>>,
    pub pending_requests: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub active_session: Arc<RwLock<Option<ActiveHostSession>>>,
    pub shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
    pub active_mirror_session: Arc<RwLock<Option<ActiveMirrorSession>>>,
    pub mirror_shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
    pub relay: LocalFrameRelay,
    pub input: InputController,
}

pub fn spawn_host_server(state: HostServerState) {
    tokio::spawn(async move {
        let port = { state.config.read().await.port };
        let app_router = Router::new()
            .route("/api/info", get(http_info))
            .route("/ws", get(ws_handler))
            .with_state(state.clone());

        let bind_addr: SocketAddr = format!("0.0.0.0:{port}").parse().unwrap();
        let listener = match tokio::net::TcpListener::bind(bind_addr).await {
            Ok(l) => l,
            Err(err) => {
                tracing::error!("Falha ao iniciar servidor na porta {port}: {err}");
                let _ = state.app.emit(
                    "server-error",
                    format!("Porta {port} ocupada ou bloqueada: {err}"),
                );
                return;
            }
        };

        tracing::info!("Servidor LocalControl ouvindo em {bind_addr}");
        if let Err(err) = axum::serve(
            listener,
            app_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        {
            tracing::error!("Servidor HTTP/WS encerrado com erro: {err}");
        }
    });
}

async fn http_info(State(state): State<HostServerState>) -> Json<DeviceHttpInfo> {
    let cfg = state.config.read().await.clone();
    Json(DeviceHttpInfo {
        device_id: cfg.device_id,
        alias: cfg.alias,
        os: current_os_name(),
        port: cfg.port,
        role: cfg.role,
        accepting_control: cfg.accepting_control,
        auth_mode: cfg.auth_mode,
        version: APP_VERSION.to_string(),
    })
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<HostServerState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_session(socket, addr, state))
}

async fn send_json(
    sender: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    msg: &ServerMsg,
) -> bool {
    match serde_json::to_string(msg) {
        Ok(txt) => sender.send(Message::Text(txt.into())).await.is_ok(),
        Err(_) => false,
    }
}

async fn handle_ws_session(socket: WebSocket, remote_addr: SocketAddr, state: HostServerState) {
    let (mut ws_tx, mut ws_rx) = socket.split();

    // 1. Wait for ClientMsg::Hello
    let hello = tokio::time::timeout(Duration::from_secs(6), async {
        while let Some(Ok(msg)) = ws_rx.next().await {
            if let Message::Text(txt) = msg {
                if let Ok(parsed) = serde_json::from_str::<ClientMsg>(&txt) {
                    return Some(parsed);
                }
            }
        }
        None
    })
    .await;

    let (client_device_id, client_alias, client_pin, session_mode) = match hello {
        Ok(Some(ClientMsg::Hello {
            device_id,
            alias,
            pin,
            mode,
        })) => (
            device_id,
            alias,
            pin,
            mode.unwrap_or_else(|| "control".to_string()),
        ),
        _ => {
            let _ = send_json(
                &mut ws_tx,
                &ServerMsg::Rejected {
                    reason: "Handshake inválido ou tempo esgotado.".to_string(),
                },
            )
            .await;
            return;
        }
    };

    let is_mirror = session_mode == "mirror";
    let cfg = state.config.read().await.clone();

    if !cfg.accepting_control {
        let _ = send_json(
            &mut ws_tx,
            &ServerMsg::Rejected {
                reason: "Este computador não está aceitando conexões no momento.".to_string(),
            },
        )
        .await;
        return;
    }

    if state.active_session.read().await.is_some()
        || state.active_mirror_session.read().await.is_some()
    {
        let _ = send_json(
            &mut ws_tx,
            &ServerMsg::Rejected {
                reason: "Já existe uma sessão ativa neste computador.".to_string(),
            },
        )
        .await;
        return;
    }

    // 2. Authenticate via PIN or interactive Manual Approval
    if cfg.auth_mode == "pin" {
        if client_pin.as_deref() != Some(cfg.pin.as_str()) {
            let _ = send_json(
                &mut ws_tx,
                &ServerMsg::Rejected {
                    reason: "PIN incorreto.".to_string(),
                },
            )
            .await;
            return;
        }
    } else {
        if !send_json(&mut ws_tx, &ServerMsg::PendingApproval).await {
            return;
        }
        let request_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel::<bool>();
        {
            let mut map = state.pending_requests.lock().await;
            map.insert(request_id.clone(), tx);
        }

        let req_payload = IncomingControlRequest {
            request_id: request_id.clone(),
            device_id: client_device_id,
            alias: client_alias.clone(),
            remote_ip: remote_addr.ip().to_string(),
            kind: if is_mirror {
                "mirror".to_string()
            } else {
                "control".to_string()
            },
        };
        let _ = state.app.emit("incoming-control-request", req_payload);

        if let Some(win) = state.app.get_webview_window("main") {
            let _ = win.unminimize();
            let _ = win.set_focus();
        }

        let approved = tokio::time::timeout(Duration::from_secs(45), rx).await;
        {
            let mut map = state.pending_requests.lock().await;
            map.remove(&request_id);
        }

        match approved {
            Ok(Ok(true)) => {}
            Ok(Ok(false)) => {
                let _ = send_json(
                    &mut ws_tx,
                    &ServerMsg::Rejected {
                        reason: "Solicitação recusada pelo usuário.".to_string(),
                    },
                )
                .await;
                return;
            }
            _ => {
                let _ = send_json(
                    &mut ws_tx,
                    &ServerMsg::Rejected {
                        reason: "Tempo de aprovação expirado (45s).".to_string(),
                    },
                )
                .await;
                return;
            }
        }
    }

    if is_mirror {
        handle_incoming_mirror_session(ws_tx, ws_rx, remote_addr, client_alias, cfg.alias, state)
            .await;
    } else {
        handle_incoming_control_session(ws_tx, ws_rx, remote_addr, client_alias, cfg, state).await;
    }
}

async fn handle_incoming_mirror_session(
    mut ws_tx: futures_util::stream::SplitSink<WebSocket, Message>,
    mut ws_rx: futures_util::stream::SplitStream<WebSocket>,
    remote_addr: SocketAddr,
    presenter_alias: String,
    my_alias: String,
    state: HostServerState,
) {
    let session_id = Uuid::new_v4().to_string();
    let mirror_info = ActiveMirrorSession {
        session_id: session_id.clone(),
        presenter_alias,
        presenter_ip: remote_addr.ip().to_string(),
        started_at_ms: now_ms(),
    };

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    {
        let mut active = state.active_mirror_session.write().await;
        if active.is_some() || state.active_session.read().await.is_some() {
            let _ = send_json(
                &mut ws_tx,
                &ServerMsg::Rejected {
                    reason: "Sessão concorrente detectada.".to_string(),
                },
            )
            .await;
            return;
        }
        *active = Some(mirror_info.clone());
    }
    *state.mirror_shutdown_tx.lock().await = Some(shutdown_tx);
    let _ = state
        .app
        .emit("mirror-session-changed", Some(mirror_info));

    if !send_json(
        &mut ws_tx,
        &ServerMsg::WelcomeMirror {
            session_id,
            alias: my_alias,
        },
    )
    .await
    {
        cleanup_mirror_session(&state).await;
        return;
    }

    let (reply_tx, mut reply_rx) = mpsc::channel::<ServerMsg>(16);

    let writer_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(reply) = reply_rx.recv() => {
                    if !send_json(&mut ws_tx, &reply).await {
                        break;
                    }
                }
                res = shutdown_rx.changed() => {
                    if res.is_ok() && *shutdown_rx.borrow() {
                        let _ = send_json(&mut ws_tx, &ServerMsg::SessionEnded {
                            reason: "O computador de destino encerrou o espelhamento.".to_string(),
                        }).await;
                        break;
                    }
                }
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Binary(bytes) => {
                state.relay.push_frame(bytes.to_vec());
            }
            Message::Text(txt) => {
                if let Ok(cmd) = serde_json::from_str::<ClientMsg>(&txt) {
                    match cmd {
                        ClientMsg::Ping { ts_ms } => {
                            let _ = reply_tx.send(ServerMsg::Pong { ts_ms }).await;
                        }
                        ClientMsg::Disconnect => break,
                        _ => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    writer_task.abort();
    cleanup_mirror_session(&state).await;
}

async fn handle_incoming_control_session(
    mut ws_tx: futures_util::stream::SplitSink<WebSocket, Message>,
    mut ws_rx: futures_util::stream::SplitStream<WebSocket>,
    remote_addr: SocketAddr,
    client_alias: String,
    cfg: AppConfig,
    state: HostServerState,
) {
    let monitors = match list_monitors() {
        Ok(m) if !m.is_empty() => m,
        Ok(_) => {
            let _ = send_json(
                &mut ws_tx,
                &ServerMsg::Rejected {
                    reason: "Nenhum monitor detectado no computador controlado.".to_string(),
                },
            )
            .await;
            return;
        }
        Err(err) => {
            let _ = send_json(&mut ws_tx, &ServerMsg::Rejected { reason: err }).await;
            return;
        }
    };

    let primary_idx = monitors.iter().position(|m| m.is_primary).unwrap_or(0);
    let session_id = Uuid::new_v4().to_string();
    let allow_input = cfg.allow_input;
    let session_info = ActiveHostSession {
        session_id: session_id.clone(),
        controller_alias: client_alias,
        controller_ip: remote_addr.ip().to_string(),
        allow_input,
        started_at_ms: now_ms(),
    };

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    {
        let mut active = state.active_session.write().await;
        if active.is_some() || state.active_mirror_session.read().await.is_some() {
            let _ = send_json(
                &mut ws_tx,
                &ServerMsg::Rejected {
                    reason: "Sessão concorrente detectada.".to_string(),
                },
            )
            .await;
            return;
        }
        *active = Some(session_info.clone());
    }
    *state.shutdown_tx.lock().await = Some(shutdown_tx);
    let _ = state.app.emit("host-session-changed", Some(session_info));

    if !send_json(
        &mut ws_tx,
        &ServerMsg::Welcome {
            session_id,
            alias: cfg.alias,
            monitors: monitors.clone(),
            active_monitor: primary_idx,
            allow_input,
        },
    )
    .await
    {
        cleanup_host_session(&state).await;
        return;
    }

    let active_monitor = Arc::new(AtomicUsize::new(primary_idx));
    let quality = Arc::new(AtomicU8::new(cfg.quality));
    let max_width = Arc::new(AtomicU32::new(cfg.max_width));
    let max_fps = Arc::new(AtomicU8::new(cfg.max_fps));
    let force_keyframe = Arc::new(AtomicBool::new(true));
    let capture_running = Arc::new(AtomicBool::new(true));

    // Latest-frame watch channel prevents stale frame queueing and minimizes latency
    let (frame_tx, mut frame_rx) = watch::channel((0u64, Vec::<u8>::new()));
    let (ctrl_reply_tx, mut ctrl_reply_rx) = mpsc::channel::<ServerMsg>(16);

    {
        let active_monitor = active_monitor.clone();
        let quality = quality.clone();
        let max_width = max_width.clone();
        let max_fps = max_fps.clone();
        let force_keyframe = force_keyframe.clone();
        let capture_running = capture_running.clone();

        std::thread::spawn(move || {
            let mut capturer = MonitorCapturer::new();
            let mut bufs = CaptureBuffers::new();
            let mut last_hash: Option<u64> = None;
            let mut seq: u64 = 0;
            let mut last_sent = Instant::now() - Duration::from_secs(2);

            while capture_running.load(Ordering::Relaxed) {
                let tick_start = Instant::now();
                let fps = max_fps.load(Ordering::Relaxed).clamp(5, 60) as u64;
                let frame_budget = Duration::from_millis(1000 / fps);
                let mon_idx = active_monitor.load(Ordering::Relaxed);
                let q = quality.load(Ordering::Relaxed);
                let mw = max_width.load(Ordering::Relaxed);
                let forced = force_keyframe.swap(false, Ordering::Relaxed)
                    || last_sent.elapsed() >= Duration::from_millis(1000);

                match capturer.capture_next_jpeg(
                    mon_idx,
                    q,
                    mw,
                    last_hash,
                    forced,
                    frame_budget,
                    &mut bufs,
                ) {
                    Ok(Some(frame)) => {
                        last_hash = Some(frame.hash);
                        seq += 1;
                        last_sent = Instant::now();
                        let packet = encode_video_frame(
                            mon_idx as u16,
                            frame.width,
                            frame.height,
                            seq,
                            &frame.jpeg,
                        );
                        let _ = frame_tx.send((seq, packet));
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!("Captura falhou temporariamente: {err}");
                        std::thread::sleep(Duration::from_millis(120));
                    }
                }

                let elapsed = tick_start.elapsed();
                if elapsed < frame_budget {
                    std::thread::sleep(frame_budget - elapsed);
                }
            }
        });
    }

    let monitors_shared = Arc::new(RwLock::new(monitors));

    let writer_task = tokio::spawn(async move {
        let mut last_sent_seq = 0u64;
        loop {
            tokio::select! {
                res = frame_rx.changed() => {
                    if res.is_err() {
                        break;
                    }
                    let (seq, packet) = {
                        let borrowed = frame_rx.borrow_and_update();
                        if borrowed.0 == last_sent_seq || borrowed.1.is_empty() {
                            continue;
                        }
                        (borrowed.0, borrowed.1.clone())
                    };
                    last_sent_seq = seq;
                    if ws_tx.send(Message::Binary(packet.into())).await.is_err() {
                        break;
                    }
                }
                Some(reply) = ctrl_reply_rx.recv() => {
                    if !send_json(&mut ws_tx, &reply).await {
                        break;
                    }
                }
                res = shutdown_rx.changed() => {
                    if res.is_ok() && *shutdown_rx.borrow() {
                        let _ = send_json(&mut ws_tx, &ServerMsg::SessionEnded {
                            reason: "Sessão encerrada pelo computador controlado.".to_string()
                        }).await;
                        break;
                    }
                }
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Text(txt) => {
                if let Ok(cmd) = serde_json::from_str::<ClientMsg>(&txt) {
                    match cmd {
                        ClientMsg::MouseMove { x_norm, y_norm } if allow_input => {
                            let mon_idx = active_monitor.load(Ordering::Relaxed);
                            let mons = monitors_shared.read().await;
                            if let Some(m) = mons.get(mon_idx).or_else(|| mons.first()) {
                                state.input.send(InputCommand::MouseMove {
                                    x_norm,
                                    y_norm,
                                    monitor: m.clone(),
                                });
                            }
                        }
                        ClientMsg::MouseButton {
                            button,
                            down,
                            x_norm,
                            y_norm,
                        } if allow_input => {
                            let mon_idx = active_monitor.load(Ordering::Relaxed);
                            let mons = monitors_shared.read().await;
                            if let Some(m) = mons.get(mon_idx).or_else(|| mons.first()) {
                                state.input.send(InputCommand::MouseButton {
                                    button,
                                    down,
                                    x_norm,
                                    y_norm,
                                    monitor: m.clone(),
                                });
                            }
                        }
                        ClientMsg::MouseScroll { delta_x, delta_y } if allow_input => {
                            state
                                .input
                                .send(InputCommand::MouseScroll { delta_x, delta_y });
                        }
                        ClientMsg::KeyEvent {
                            code,
                            key,
                            down,
                            ctrl,
                            alt,
                            shift,
                            meta,
                        } if allow_input => {
                            state.input.send(InputCommand::KeyEvent {
                                code,
                                key,
                                down,
                                ctrl,
                                alt,
                                shift,
                                meta,
                            });
                        }
                        ClientMsg::Combo { keys } if allow_input => {
                            state.input.send(InputCommand::Combo { keys });
                        }
                        ClientMsg::SetMonitor { index } => {
                            if let Ok(fresh) = list_monitors() {
                                if !fresh.is_empty() {
                                    let clamped = index.min(fresh.len() - 1);
                                    active_monitor.store(clamped, Ordering::Relaxed);
                                    force_keyframe.store(true, Ordering::Relaxed);
                                    *monitors_shared.write().await = fresh.clone();
                                    let _ = ctrl_reply_tx
                                        .send(ServerMsg::MonitorsChanged {
                                            monitors: fresh,
                                            active_monitor: clamped,
                                        })
                                        .await;
                                }
                            }
                        }
                        ClientMsg::SetQuality {
                            quality: q,
                            max_width: mw,
                            max_fps: fps,
                        } => {
                            quality.store(q.clamp(25, 95), Ordering::Relaxed);
                            max_width.store(mw, Ordering::Relaxed);
                            max_fps.store(fps.clamp(5, 60), Ordering::Relaxed);
                            force_keyframe.store(true, Ordering::Relaxed);
                        }
                        ClientMsg::SetClipboard { text } if allow_input => {
                            let _ = write_clipboard_text(&text);
                        }
                        ClientMsg::GetClipboard => {
                            if let Ok(text) = read_clipboard_text() {
                                let _ = ctrl_reply_tx
                                    .send(ServerMsg::ClipboardData { text })
                                    .await;
                            }
                        }
                        ClientMsg::Ping { ts_ms } => {
                            let _ = ctrl_reply_tx.send(ServerMsg::Pong { ts_ms }).await;
                        }
                        ClientMsg::Disconnect => {
                            break;
                        }
                        _ => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    capture_running.store(false, Ordering::Relaxed);
    writer_task.abort();
    cleanup_host_session(&state).await;
}

async fn cleanup_host_session(state: &HostServerState) {
    *state.active_session.write().await = None;
    *state.shutdown_tx.lock().await = None;
    let _ = state
        .app
        .emit("host-session-changed", Option::<ActiveHostSession>::None);
}

async fn cleanup_mirror_session(state: &HostServerState) {
    *state.active_mirror_session.write().await = None;
    *state.mirror_shutdown_tx.lock().await = None;
    let _ = state
        .app
        .emit("mirror-session-changed", Option::<ActiveMirrorSession>::None);
}
