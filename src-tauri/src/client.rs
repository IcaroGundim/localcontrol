use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch, Mutex};
use tokio_tungstenite::{client_async, tungstenite::Message, WebSocketStream};

use crate::capture::{list_monitors, CaptureBuffers, MonitorCapturer};
use crate::local_relay::LocalFrameRelay;
use crate::protocol::{encode_video_frame, now_ms, ClientMsg, MonitorInfo, ServerMsg};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ControllerEvent {
    Connecting {
        target_ip: String,
        target_alias: String,
    },
    PendingApproval {
        target_alias: String,
    },
    Connected {
        session_id: String,
        alias: String,
        monitors: Vec<MonitorInfo>,
        active_monitor: usize,
        allow_input: bool,
    },
    MirrorStarted {
        session_id: String,
        alias: String,
        monitors: Vec<MonitorInfo>,
        active_monitor: usize,
    },
    MonitorsChanged {
        monitors: Vec<MonitorInfo>,
        active_monitor: usize,
    },
    ClipboardData {
        text: String,
    },
    Latency {
        rtt_ms: u64,
    },
    Disconnected {
        reason: String,
    },
}

#[derive(Clone)]
pub struct ClientSessionHandle {
    pub tx: mpsc::Sender<ClientMsg>,
    pub stop_tx: mpsc::Sender<()>,
}

async fn connect_ws_nodelay(
    ip: &str,
    port: u16,
) -> Result<WebSocketStream<TcpStream>, String> {
    let addr = format!("{ip}:{port}");
    let stream = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Tempo esgotado ao conectar em {addr}"))?
        .map_err(|e| format!("Falha ao conectar em {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let url = format!("ws://{addr}/ws");
    let (ws, _) = client_async(&url, stream)
        .await
        .map_err(|e| format!("Falha no WebSocket {url}: {e}"))?;
    Ok(ws)
}

pub async fn start_controller_session(
    app: AppHandle,
    client_slot: Arc<Mutex<Option<ClientSessionHandle>>>,
    relay: LocalFrameRelay,
    my_device_id: String,
    my_alias: String,
    target_ip: String,
    target_port: u16,
    target_alias: String,
    pin: Option<String>,
) -> Result<(), String> {
    stop_controller_session(&client_slot).await;

    let _ = app.emit(
        "controller-event",
        ControllerEvent::Connecting {
            target_ip: target_ip.clone(),
            target_alias: target_alias.clone(),
        },
    );

    let ws_stream = connect_ws_nodelay(&target_ip, target_port).await?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    let hello = ClientMsg::Hello {
        device_id: my_device_id,
        alias: my_alias,
        pin,
        mode: Some("control".to_string()),
    };
    let hello_json = serde_json::to_string(&hello).map_err(|e| e.to_string())?;
    ws_tx
        .send(Message::Text(hello_json.into()))
        .await
        .map_err(|e| format!("Falha no handshake: {e}"))?;

    let (out_tx, mut out_rx) = mpsc::channel::<ClientMsg>(256);
    let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);

    {
        let mut slot = client_slot.lock().await;
        *slot = Some(ClientSessionHandle {
            tx: out_tx.clone(),
            stop_tx,
        });
    }

    let slot_cleanup = client_slot.clone();
    tokio::spawn(async move {
        let mut ping_interval = tokio::time::interval(Duration::from_secs(2));
        let disconnect_reason: String;

        loop {
            tokio::select! {
                _ = stop_rx.recv() => {
                    let disc = serde_json::to_string(&ClientMsg::Disconnect).unwrap_or_default();
                    let _ = ws_tx.send(Message::Text(disc.into())).await;
                    let _ = ws_tx.close().await;
                    disconnect_reason = "Você desconectou da sessão.".to_string();
                    break;
                }
                _ = ping_interval.tick() => {
                    let ping = ClientMsg::Ping { ts_ms: now_ms() };
                    if let Ok(txt) = serde_json::to_string(&ping) {
                        if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                            disconnect_reason = "Conexão perdida com o computador remoto.".to_string();
                            break;
                        }
                    }
                }
                Some(cmd) = out_rx.recv() => {
                    if let Ok(txt) = serde_json::to_string(&cmd) {
                        if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                            disconnect_reason = "Conexão perdida ao enviar comando.".to_string();
                            break;
                        }
                    }
                }
                incoming = ws_rx.next() => {
                    match incoming {
                        Some(Ok(Message::Binary(bytes))) => {
                            relay.push_frame(bytes.to_vec());
                        }
                        Some(Ok(Message::Text(txt))) => {
                            if let Ok(msg) = serde_json::from_str::<ServerMsg>(&txt) {
                                match msg {
                                    ServerMsg::PendingApproval => {
                                        let _ = app.emit("controller-event", ControllerEvent::PendingApproval {
                                            target_alias: target_alias.clone(),
                                        });
                                    }
                                    ServerMsg::Welcome {
                                        session_id,
                                        alias,
                                        monitors,
                                        active_monitor,
                                        allow_input,
                                    } => {
                                        let _ = app.emit("controller-event", ControllerEvent::Connected {
                                            session_id,
                                            alias,
                                            monitors,
                                            active_monitor,
                                            allow_input,
                                        });
                                    }
                                    ServerMsg::WelcomeMirror { .. } => {}
                                    ServerMsg::Rejected { reason } => {
                                        disconnect_reason = reason;
                                        break;
                                    }
                                    ServerMsg::MonitorsChanged { monitors, active_monitor } => {
                                        let _ = app.emit("controller-event", ControllerEvent::MonitorsChanged {
                                            monitors,
                                            active_monitor,
                                        });
                                    }
                                    ServerMsg::ClipboardData { text } => {
                                        let _ = app.emit("controller-event", ControllerEvent::ClipboardData { text });
                                    }
                                    ServerMsg::Pong { ts_ms } => {
                                        let rtt = now_ms().saturating_sub(ts_ms);
                                        let _ = app.emit("controller-event", ControllerEvent::Latency { rtt_ms: rtt });
                                    }
                                    ServerMsg::SessionEnded { reason } => {
                                        disconnect_reason = reason;
                                        break;
                                    }
                                }
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            disconnect_reason = "O computador remoto encerrou a conexão.".to_string();
                            break;
                        }
                        Some(Err(err)) => {
                            disconnect_reason = format!("Erro de rede: {err}");
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }

        {
            let mut slot = slot_cleanup.lock().await;
            *slot = None;
        }
        let _ = app.emit(
            "controller-event",
            ControllerEvent::Disconnected {
                reason: disconnect_reason,
            },
        );
    });

    Ok(())
}

/// Starts mirroring THIS computer's screen to a destination PC (presenter remains in full control).
pub async fn start_mirror_session(
    app: AppHandle,
    client_slot: Arc<Mutex<Option<ClientSessionHandle>>>,
    my_device_id: String,
    my_alias: String,
    target_ip: String,
    target_port: u16,
    target_alias: String,
    pin: Option<String>,
    default_quality: u8,
    default_max_width: u32,
    default_max_fps: u8,
) -> Result<(), String> {
    stop_controller_session(&client_slot).await;

    let _ = app.emit(
        "controller-event",
        ControllerEvent::Connecting {
            target_ip: target_ip.clone(),
            target_alias: target_alias.clone(),
        },
    );

    let ws_stream = connect_ws_nodelay(&target_ip, target_port).await?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    let hello = ClientMsg::Hello {
        device_id: my_device_id,
        alias: my_alias,
        pin,
        mode: Some("mirror".to_string()),
    };
    let hello_json = serde_json::to_string(&hello).map_err(|e| e.to_string())?;
    ws_tx
        .send(Message::Text(hello_json.into()))
        .await
        .map_err(|e| format!("Falha no handshake: {e}"))?;

    let (out_tx, mut out_rx) = mpsc::channel::<ClientMsg>(64);
    let (stop_tx, mut stop_rx) = mpsc::channel::<()>(1);

    {
        let mut slot = client_slot.lock().await;
        *slot = Some(ClientSessionHandle {
            tx: out_tx,
            stop_tx,
        });
    }

    let slot_cleanup = client_slot.clone();
    tokio::spawn(async move {
        let mut ping_interval = tokio::time::interval(Duration::from_secs(2));
        let disconnect_reason: String;

        let capture_running = Arc::new(AtomicBool::new(false));
        let active_monitor = Arc::new(AtomicUsize::new(0));
        let quality = Arc::new(AtomicU8::new(default_quality));
        let max_width = Arc::new(AtomicU32::new(default_max_width));
        let max_fps = Arc::new(AtomicU8::new(default_max_fps));
        let force_keyframe = Arc::new(AtomicBool::new(true));
        let (frame_tx, mut frame_rx) = watch::channel((0u64, Vec::<u8>::new()));
        let mut last_sent_seq = 0u64;

        loop {
            tokio::select! {
                _ = stop_rx.recv() => {
                    let disc = serde_json::to_string(&ClientMsg::Disconnect).unwrap_or_default();
                    let _ = ws_tx.send(Message::Text(disc.into())).await;
                    let _ = ws_tx.close().await;
                    disconnect_reason = "Você desconectou da sessão.".to_string();
                    break;
                }
                _ = ping_interval.tick() => {
                    let ping = ClientMsg::Ping { ts_ms: now_ms() };
                    if let Ok(txt) = serde_json::to_string(&ping) {
                        if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                            disconnect_reason = "Conexão perdida com o computador de destino.".to_string();
                            break;
                        }
                    }
                }
                res = frame_rx.changed() => {
                    if res.is_ok() {
                        let (seq, packet) = {
                            let borrowed = frame_rx.borrow_and_update();
                            (borrowed.0, borrowed.1.clone())
                        };
                        if seq != last_sent_seq && !packet.is_empty() {
                            last_sent_seq = seq;
                            if ws_tx.send(Message::Binary(packet.into())).await.is_err() {
                                disconnect_reason = "Falha ao enviar quadros de espelhamento.".to_string();
                                break;
                            }
                        }
                    }
                }
                Some(cmd) = out_rx.recv() => {
                    match cmd {
                        ClientMsg::SetMonitor { index } => {
                            active_monitor.store(index, Ordering::Relaxed);
                            force_keyframe.store(true, Ordering::Relaxed);
                        }
                        ClientMsg::SetQuality { quality: q, max_width: mw, max_fps: fps } => {
                            quality.store(q.clamp(25, 95), Ordering::Relaxed);
                            max_width.store(mw, Ordering::Relaxed);
                            max_fps.store(fps.clamp(5, 60), Ordering::Relaxed);
                            force_keyframe.store(true, Ordering::Relaxed);
                        }
                        ClientMsg::Disconnect => {
                            let disc = serde_json::to_string(&ClientMsg::Disconnect).unwrap_or_default();
                            let _ = ws_tx.send(Message::Text(disc.into())).await;
                            disconnect_reason = "Você desconectou da sessão.".to_string();
                            break;
                        }
                        _ => {}
                    }
                }
                incoming = ws_rx.next() => {
                    match incoming {
                        Some(Ok(Message::Text(txt))) => {
                            if let Ok(msg) = serde_json::from_str::<ServerMsg>(&txt) {
                                match msg {
                                    ServerMsg::PendingApproval => {
                                        let _ = app.emit("controller-event", ControllerEvent::PendingApproval {
                                            target_alias: target_alias.clone(),
                                        });
                                    }
                                    ServerMsg::WelcomeMirror { session_id, alias } => {
                                        let monitors = list_monitors().unwrap_or_default();
                                        let primary_idx = monitors.iter().position(|m| m.is_primary).unwrap_or(0);
                                        active_monitor.store(primary_idx, Ordering::Relaxed);

                                        let _ = app.emit("controller-event", ControllerEvent::MirrorStarted {
                                            session_id,
                                            alias,
                                            monitors,
                                            active_monitor: primary_idx,
                                        });

                                        if !capture_running.swap(true, Ordering::SeqCst) {
                                            let cr = capture_running.clone();
                                            let am = active_monitor.clone();
                                            let q = quality.clone();
                                            let mw = max_width.clone();
                                            let mfps = max_fps.clone();
                                            let fk = force_keyframe.clone();
                                            let ftx = frame_tx.clone();

                                            std::thread::spawn(move || {
                                                let mut capturer = MonitorCapturer::new();
                                                let mut bufs = CaptureBuffers::new();
                                                let mut last_hash: Option<u64> = None;
                                                let mut seq: u64 = 0;
                                                let mut last_sent = Instant::now() - Duration::from_secs(2);

                                                while cr.load(Ordering::Relaxed) {
                                                    let tick_start = Instant::now();
                                                    let fps = mfps.load(Ordering::Relaxed).clamp(5, 60) as u64;
                                                    let frame_budget = Duration::from_millis(1000 / fps);
                                                    let mon_idx = am.load(Ordering::Relaxed);
                                                    let qual = q.load(Ordering::Relaxed);
                                                    let width = mw.load(Ordering::Relaxed);
                                                    let forced = fk.swap(false, Ordering::Relaxed)
                                                        || last_sent.elapsed() >= Duration::from_millis(1000);

                                                    match capturer.capture_next_jpeg(
                                                        mon_idx,
                                                        qual,
                                                        width,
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
                                                            let _ = ftx.send((seq, packet));
                                                        }
                                                        Ok(None) => {}
                                                        Err(_) => std::thread::sleep(Duration::from_millis(120)),
                                                    }

                                                    let elapsed = tick_start.elapsed();
                                                    if elapsed < frame_budget {
                                                        std::thread::sleep(frame_budget - elapsed);
                                                    }
                                                }
                                            });
                                        }
                                    }
                                    ServerMsg::Rejected { reason } => {
                                        disconnect_reason = reason;
                                        break;
                                    }
                                    ServerMsg::Pong { ts_ms } => {
                                        let rtt = now_ms().saturating_sub(ts_ms);
                                        let _ = app.emit("controller-event", ControllerEvent::Latency { rtt_ms: rtt });
                                    }
                                    ServerMsg::SessionEnded { reason } => {
                                        disconnect_reason = reason;
                                        break;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            disconnect_reason = "O computador de destino encerrou o espelhamento.".to_string();
                            break;
                        }
                        Some(Err(err)) => {
                            disconnect_reason = format!("Erro de rede: {err}");
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }

        capture_running.store(false, Ordering::Relaxed);
        {
            let mut slot = slot_cleanup.lock().await;
            *slot = None;
        }
        let _ = app.emit(
            "controller-event",
            ControllerEvent::Disconnected {
                reason: disconnect_reason,
            },
        );
    });

    Ok(())
}

pub async fn stop_controller_session(client_slot: &Arc<Mutex<Option<ClientSessionHandle>>>) {
    let existing = { client_slot.lock().await.take() };
    if let Some(handle) = existing {
        let _ = handle.stop_tx.send(()).await;
    }
}
