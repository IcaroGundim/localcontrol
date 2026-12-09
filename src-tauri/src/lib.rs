mod capture;
mod client;
mod config;
mod discovery;
mod input;
mod protocol;
mod server;
mod updater;

use std::collections::HashMap;
use std::sync::Arc;
use tauri::{
    ipc::{Channel, InvokeResponseBody},
    AppHandle, Manager, State,
};
use tokio::sync::{mpsc, oneshot, watch, Mutex, RwLock};

use client::{
    start_controller_session, start_mirror_session, stop_controller_session, ClientSessionHandle,
};
use config::{current_os_name, generate_pin, load_config, save_config, AppConfig};
use discovery::{get_local_ipv4s, probe_peer_http, sorted_peers, spawn_discovery_service};
use input::{read_clipboard_text, write_clipboard_text, InputController};
use protocol::{ActiveHostSession, ActiveMirrorSession, ClientMsg, PeerInfo, APP_VERSION};
use server::{spawn_host_server, HostServerState};
use updater::{
    check_for_updates, cleanup_old_updater_files, download_and_install_update, UpdateInfo,
};

pub struct AppState {
    pub config: Arc<RwLock<AppConfig>>,
    pub peers: Arc<RwLock<HashMap<String, PeerInfo>>>,
    pub pending_requests: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub active_host_session: Arc<RwLock<Option<ActiveHostSession>>>,
    pub host_shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
    pub active_mirror_session: Arc<RwLock<Option<ActiveMirrorSession>>>,
    pub mirror_shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
    pub mirror_channel: Arc<Mutex<Option<Channel<InvokeResponseBody>>>>,
    pub discovery_trigger_tx: mpsc::Sender<()>,
    pub input: InputController,
    pub client_session: Arc<Mutex<Option<ClientSessionHandle>>>,
}

#[derive(serde::Serialize)]
struct SelfDeviceInfo {
    config: AppConfig,
    os: String,
    local_ips: Vec<String>,
    version: String,
}

#[tauri::command]
async fn get_self_info(state: State<'_, AppState>) -> Result<SelfDeviceInfo, String> {
    let cfg = state.config.read().await.clone();
    Ok(SelfDeviceInfo {
        config: cfg,
        os: current_os_name(),
        local_ips: get_local_ipv4s(),
        version: APP_VERSION.to_string(),
    })
}

#[tauri::command]
async fn update_config(
    state: State<'_, AppState>,
    alias: Option<String>,
    role: Option<String>,
    accepting_control: Option<bool>,
    auth_mode: Option<String>,
    pin: Option<String>,
    allow_input: Option<bool>,
    quality: Option<u8>,
    max_width: Option<u32>,
    max_fps: Option<u8>,
    theme: Option<String>,
) -> Result<AppConfig, String> {
    let updated = {
        let mut cfg = state.config.write().await;
        if let Some(a) = alias {
            let trimmed = a.trim().to_string();
            if !trimmed.is_empty() {
                cfg.alias = trimmed;
            }
        }
        if let Some(r) = role {
            if r == "controller" || r == "controlled" {
                cfg.role = r;
            }
        }
        if let Some(acc) = accepting_control {
            cfg.accepting_control = acc;
        }
        if let Some(mode) = auth_mode {
            if mode == "manual" || mode == "pin" {
                cfg.auth_mode = mode;
            }
        }
        if let Some(p) = pin {
            let clean: String = p.chars().filter(|c| c.is_ascii_digit()).take(8).collect();
            if clean.len() >= 4 {
                cfg.pin = clean;
            }
        }
        if let Some(inp) = allow_input {
            cfg.allow_input = inp;
        }
        if let Some(q) = quality {
            cfg.quality = q.clamp(25, 95);
        }
        if let Some(mw) = max_width {
            cfg.max_width = mw;
        }
        if let Some(fps) = max_fps {
            cfg.max_fps = fps.clamp(5, 60);
        }
        if let Some(t) = theme {
            if t == "dark" || t == "light" {
                cfg.theme = t;
            }
        }
        save_config(&cfg)?;
        cfg.clone()
    };

    let _ = state.discovery_trigger_tx.try_send(());
    Ok(updated)
}

#[tauri::command]
async fn regenerate_pin(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let updated = {
        let mut cfg = state.config.write().await;
        cfg.pin = generate_pin();
        save_config(&cfg)?;
        cfg.clone()
    };
    Ok(updated)
}

#[tauri::command]
async fn get_peers(state: State<'_, AppState>) -> Result<Vec<PeerInfo>, String> {
    let map = state.peers.read().await;
    Ok(sorted_peers(&map))
}

#[tauri::command]
async fn refresh_discovery(state: State<'_, AppState>) -> Result<(), String> {
    let _ = state.discovery_trigger_tx.try_send(());
    Ok(())
}

#[tauri::command]
async fn probe_manual_peer(
    state: State<'_, AppState>,
    ip: String,
    port: Option<u16>,
) -> Result<PeerInfo, String> {
    let clean_ip = ip.trim().to_string();
    if clean_ip.is_empty() {
        return Err("Informe um endereço IP válido.".to_string());
    }
    let default_port = { state.config.read().await.port };
    let target_port = port.unwrap_or(default_port);
    let peer = probe_peer_http(&clean_ip, target_port).await?;
    {
        let mut map = state.peers.write().await;
        map.insert(peer.device_id.clone(), peer.clone());
    }
    Ok(peer)
}

#[tauri::command]
async fn respond_control_request(
    state: State<'_, AppState>,
    request_id: String,
    accept: bool,
) -> Result<(), String> {
    let sender = {
        let mut map = state.pending_requests.lock().await;
        map.remove(&request_id)
    };
    if let Some(tx) = sender {
        let _ = tx.send(accept);
    }
    Ok(())
}

#[tauri::command]
async fn get_active_host_session(
    state: State<'_, AppState>,
) -> Result<Option<ActiveHostSession>, String> {
    Ok(state.active_host_session.read().await.clone())
}

#[tauri::command]
async fn terminate_host_session(state: State<'_, AppState>) -> Result<(), String> {
    let tx_opt = { state.host_shutdown_tx.lock().await.take() };
    if let Some(tx) = tx_opt {
        let _ = tx.send(true);
    }
    Ok(())
}

#[tauri::command]
async fn register_mirror_channel(
    state: State<'_, AppState>,
    on_frame: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let mut guard = state.mirror_channel.lock().await;
    *guard = Some(on_frame);
    Ok(())
}

#[tauri::command]
async fn get_active_mirror_session(
    state: State<'_, AppState>,
) -> Result<Option<ActiveMirrorSession>, String> {
    Ok(state.active_mirror_session.read().await.clone())
}

#[tauri::command]
async fn terminate_mirror_session(state: State<'_, AppState>) -> Result<(), String> {
    let tx_opt = { state.mirror_shutdown_tx.lock().await.take() };
    if let Some(tx) = tx_opt {
        let _ = tx.send(true);
    }
    Ok(())
}

#[tauri::command]
async fn connect_to_peer(
    app: AppHandle,
    state: State<'_, AppState>,
    ip: String,
    port: u16,
    alias: String,
    pin: Option<String>,
    on_frame: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    start_controller_session(
        app,
        state.client_session.clone(),
        cfg.device_id,
        cfg.alias,
        ip,
        port,
        alias,
        pin,
        on_frame,
    )
    .await
}

#[tauri::command]
async fn start_mirror_to_peer(
    app: AppHandle,
    state: State<'_, AppState>,
    ip: String,
    port: u16,
    alias: String,
    pin: Option<String>,
) -> Result<(), String> {
    let cfg = state.config.read().await.clone();
    start_mirror_session(
        app,
        state.client_session.clone(),
        cfg.device_id,
        cfg.alias,
        ip,
        port,
        alias,
        pin,
        cfg.quality,
        cfg.max_width,
        cfg.max_fps,
    )
    .await
}

#[tauri::command]
async fn disconnect_remote(state: State<'_, AppState>) -> Result<(), String> {
    stop_controller_session(&state.client_session).await;
    Ok(())
}

#[tauri::command]
async fn send_remote_msg(state: State<'_, AppState>, msg: ClientMsg) -> Result<(), String> {
    let tx_opt = {
        let guard = state.client_session.lock().await;
        guard.as_ref().map(|h| h.tx.clone())
    };
    if let Some(tx) = tx_opt {
        let _ = tx.try_send(msg);
    }
    Ok(())
}

#[tauri::command]
async fn read_local_clipboard() -> Result<String, String> {
    read_clipboard_text()
}

#[tauri::command]
async fn write_local_clipboard(text: String) -> Result<(), String> {
    write_clipboard_text(&text)
}

#[tauri::command]
async fn check_app_update(repo: Option<String>) -> Result<UpdateInfo, String> {
    check_for_updates(repo).await
}

#[tauri::command]
async fn install_app_update(app: AppHandle, asset_url: String) -> Result<(), String> {
    download_and_install_update(app, asset_url).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt::try_init();
    cleanup_old_updater_files();

    let initial_cfg = load_config();
    let config = Arc::new(RwLock::new(initial_cfg));
    let peers = Arc::new(RwLock::new(HashMap::new()));
    let pending_requests = Arc::new(Mutex::new(HashMap::new()));
    let active_host_session = Arc::new(RwLock::new(None));
    let host_shutdown_tx = Arc::new(Mutex::new(None));
    let active_mirror_session = Arc::new(RwLock::new(None));
    let mirror_shutdown_tx = Arc::new(Mutex::new(None));
    let mirror_channel = Arc::new(Mutex::new(None));
    let (discovery_trigger_tx, discovery_trigger_rx) = mpsc::channel(16);
    let input = InputController::spawn();
    let client_session = Arc::new(Mutex::new(None));

    let app_state = AppState {
        config: config.clone(),
        peers: peers.clone(),
        pending_requests: pending_requests.clone(),
        active_host_session: active_host_session.clone(),
        host_shutdown_tx: host_shutdown_tx.clone(),
        active_mirror_session: active_mirror_session.clone(),
        mirror_shutdown_tx: mirror_shutdown_tx.clone(),
        mirror_channel: mirror_channel.clone(),
        discovery_trigger_tx,
        input: input.clone(),
        client_session,
    };

    tauri::Builder::default()
        .manage(app_state)
        .setup(move |app| {
            let handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                spawn_discovery_service(
                    handle.clone(),
                    config.clone(),
                    peers.clone(),
                    discovery_trigger_rx,
                );
                spawn_host_server(HostServerState {
                    app: handle,
                    config,
                    pending_requests,
                    active_session: active_host_session,
                    shutdown_tx: host_shutdown_tx,
                    active_mirror_session,
                    mirror_shutdown_tx,
                    mirror_channel,
                    input,
                });
            });

            let _ = app.get_webview_window("main");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_self_info,
            update_config,
            regenerate_pin,
            get_peers,
            refresh_discovery,
            probe_manual_peer,
            respond_control_request,
            get_active_host_session,
            terminate_host_session,
            register_mirror_channel,
            get_active_mirror_session,
            terminate_mirror_session,
            connect_to_peer,
            start_mirror_to_peer,
            disconnect_remote,
            send_remote_msg,
            read_local_clipboard,
            write_local_clipboard,
            check_app_update,
            install_app_update,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao iniciar LocalControl");
}
