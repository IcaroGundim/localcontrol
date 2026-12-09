use local_ip_address::{list_afinet_netifas, local_ip};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, RwLock};

use crate::config::{current_os_name, AppConfig};
use crate::protocol::{
    now_ms, APP_VERSION, DeviceHttpInfo, DiscoveryBeacon, PeerInfo, MULTICAST_ADDR,
};

pub fn get_local_ipv4s() -> Vec<String> {
    let mut ips = Vec::new();
    if let Ok(ifaces) = list_afinet_netifas() {
        for (_name, ip) in ifaces {
            if let IpAddr::V4(v4) = ip {
                if !v4.is_loopback() && !v4.is_link_local() {
                    let s = v4.to_string();
                    if !ips.contains(&s) {
                        ips.push(s);
                    }
                }
            }
        }
    }
    if ips.is_empty() {
        if let Ok(IpAddr::V4(v4)) = local_ip() {
            if !v4.is_loopback() {
                ips.push(v4.to_string());
            }
        }
    }
    ips
}

fn create_discovery_socket(port: u16) -> Result<UdpSocket, String> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("Falha ao criar socket UDP: {e}"))?;
    socket
        .set_reuse_address(true)
        .map_err(|e| format!("SO_REUSEADDR falhou: {e}"))?;
    socket
        .set_broadcast(true)
        .map_err(|e| format!("SO_BROADCAST falhou: {e}"))?;
    let addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
    socket
        .bind(&addr.into())
        .map_err(|e| format!("Falha ao bindar UDP {port}: {e}"))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("set_nonblocking falhou: {e}"))?;

    let multicast_ip: Ipv4Addr = MULTICAST_ADDR.parse().unwrap();
    let _ = socket.join_multicast_v4(&multicast_ip, &Ipv4Addr::UNSPECIFIED);
    if let Ok(ifaces) = list_afinet_netifas() {
        for (_name, ip) in ifaces {
            if let IpAddr::V4(v4) = ip {
                if !v4.is_loopback() {
                    let _ = socket.join_multicast_v4(&multicast_ip, &v4);
                }
            }
        }
    }

    Ok(socket.into())
}

fn build_beacon(cfg: &AppConfig, kind: &str) -> DiscoveryBeacon {
    DiscoveryBeacon {
        kind: kind.to_string(),
        device_id: cfg.device_id.clone(),
        alias: cfg.alias.clone(),
        os: current_os_name(),
        port: cfg.port,
        role: cfg.role.clone(),
        accepting_control: cfg.accepting_control,
        auth_mode: cfg.auth_mode.clone(),
        version: APP_VERSION.to_string(),
    }
}

pub fn spawn_discovery_service(
    app: AppHandle,
    config: Arc<RwLock<AppConfig>>,
    peers: Arc<RwLock<HashMap<String, PeerInfo>>>,
    mut trigger_rx: mpsc::Receiver<()>,
) {
    tokio::spawn(async move {
        let discovery_port = { config.read().await.discovery_port };
        let std_sock = match create_discovery_socket(discovery_port) {
            Ok(s) => s,
            Err(err) => {
                tracing::error!("Descoberta LAN indisponível: {err}");
                return;
            }
        };

        let sock = match tokio::net::UdpSocket::from_std(std_sock) {
            Ok(s) => Arc::new(s),
            Err(err) => {
                tracing::error!("Erro ao converter socket UDP para Tokio: {err}");
                return;
            }
        };

        let multicast_target: SocketAddr =
            format!("{MULTICAST_ADDR}:{discovery_port}").parse().unwrap();
        let broadcast_target: SocketAddr =
            format!("255.255.255.255:{discovery_port}").parse().unwrap();

        // Initial discovery probe so peers show up immediately
        {
            let cfg = config.read().await.clone();
            if let Ok(bytes) = serde_json::to_vec(&build_beacon(&cfg, "discover")) {
                let _ = sock.send_to(&bytes, multicast_target).await;
                let _ = sock.send_to(&bytes, broadcast_target).await;
            }
        }

        let mut buf = [0u8; 4096];
        let mut announce_interval = tokio::time::interval(Duration::from_secs(2));
        let mut prune_interval = tokio::time::interval(Duration::from_secs(3));

        loop {
            tokio::select! {
                _ = announce_interval.tick() => {
                    let cfg = config.read().await.clone();
                    if let Ok(bytes) = serde_json::to_vec(&build_beacon(&cfg, "announce")) {
                        let _ = sock.send_to(&bytes, multicast_target).await;
                        let _ = sock.send_to(&bytes, broadcast_target).await;
                    }
                }
                Some(_) = trigger_rx.recv() => {
                    let cfg = config.read().await.clone();
                    if let Ok(bytes) = serde_json::to_vec(&build_beacon(&cfg, "discover")) {
                        let _ = sock.send_to(&bytes, multicast_target).await;
                        let _ = sock.send_to(&bytes, broadcast_target).await;
                    }
                }
                _ = prune_interval.tick() => {
                    let cutoff = now_ms().saturating_sub(7_500);
                    let mut map = peers.write().await;
                    let before = map.len();
                    map.retain(|_, p| p.last_seen_ms >= cutoff);
                    if map.len() != before {
                        let list: Vec<PeerInfo> = sorted_peers(&map);
                        drop(map);
                        let _ = app.emit("peers-updated", list);
                    }
                }
                recv_res = sock.recv_from(&mut buf) => {
                    if let Ok((len, src_addr)) = recv_res {
                        if let Ok(beacon) = serde_json::from_slice::<DiscoveryBeacon>(&buf[..len]) {
                            let my_id = { config.read().await.device_id.clone() };
                            if beacon.device_id == my_id {
                                continue;
                            }
                            let peer = PeerInfo {
                                device_id: beacon.device_id.clone(),
                                alias: beacon.alias.clone(),
                                os: beacon.os.clone(),
                                ip: src_addr.ip().to_string(),
                                port: beacon.port,
                                role: beacon.role.clone(),
                                accepting_control: beacon.accepting_control,
                                auth_mode: beacon.auth_mode.clone(),
                                version: beacon.version.clone(),
                                last_seen_ms: now_ms(),
                            };

                            {
                                let mut map = peers.write().await;
                                map.insert(peer.device_id.clone(), peer);
                                let list = sorted_peers(&map);
                                drop(map);
                                let _ = app.emit("peers-updated", list);
                            }

                            if beacon.kind == "discover" {
                                let cfg = config.read().await.clone();
                                if let Ok(reply) = serde_json::to_vec(&build_beacon(&cfg, "announce")) {
                                    let _ = sock.send_to(&reply, src_addr).await;
                                }
                            }
                        }
                    }
                }
            }
        }
    });
}

pub fn sorted_peers(map: &HashMap<String, PeerInfo>) -> Vec<PeerInfo> {
    let mut list: Vec<PeerInfo> = map.values().cloned().collect();
    list.sort_by(|a, b| {
        b.accepting_control
            .cmp(&a.accepting_control)
            .then_with(|| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()))
    });
    list
}

/// Probes a host directly over TCP HTTP `GET /api/info` for manual IP connections (or VPN/Tailscale).
pub async fn probe_peer_http(ip: &str, port: u16) -> Result<PeerInfo, String> {
    let addr = format!("{ip}:{port}");
    let mut stream = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Tempo esgotado ao conectar em {addr}"))?
        .map_err(|e| format!("Não foi possível conectar em {addr}: {e}"))?;

    let req = format!(
        "GET /api/info HTTP/1.1\r\nHost: {ip}:{port}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("Erro ao enviar probe HTTP: {e}"))?;

    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(4), stream.read_to_end(&mut raw))
        .await
        .map_err(|_| "Timeout ao ler resposta do dispositivo".to_string())?
        .map_err(|e| format!("Erro ao ler resposta HTTP: {e}"))?;

    let text = String::from_utf8_lossy(&raw);
    let body = text
        .split("\r\n\r\n")
        .nth(1)
        .ok_or_else(|| "Resposta HTTP inválida do dispositivo".to_string())?;

    let info: DeviceHttpInfo = serde_json::from_str(body.trim())
        .map_err(|e| format!("JSON inválido retornado por {addr}: {e}"))?;

    Ok(PeerInfo {
        device_id: info.device_id,
        alias: info.alias,
        os: info.os,
        ip: ip.to_string(),
        port: info.port,
        role: info.role,
        accepting_control: info.accepting_control,
        auth_mode: info.auth_mode,
        version: info.version,
        last_seen_ms: now_ms(),
    })
}
