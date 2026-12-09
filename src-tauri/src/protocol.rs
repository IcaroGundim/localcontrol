use serde::{Deserialize, Serialize};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MULTICAST_ADDR: &str = "239.255.77.88";
pub const DEFAULT_DISCOVERY_PORT: u16 = 55318;
pub const DEFAULT_CONTROL_PORT: u16 = 55319;
pub const FRAME_KIND_VIDEO: u8 = 0x01;
pub const FRAME_KIND_CURSOR: u8 = 0x02;
pub const FRAME_HEADER_LEN: usize = 19;
pub const CURSOR_PACKET_LEN: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryBeacon {
    pub kind: String, // "announce" | "discover"
    pub device_id: String,
    pub alias: String,
    pub os: String,
    pub port: u16,
    pub role: String, // "controller" | "controlled"
    pub accepting_control: bool,
    pub auth_mode: String, // "manual" | "pin"
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub device_id: String,
    pub alias: String,
    pub os: String,
    pub ip: String,
    pub port: u16,
    pub role: String,
    pub accepting_control: bool,
    pub auth_mode: String,
    pub version: String,
    pub last_seen_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceHttpInfo {
    pub device_id: String,
    pub alias: String,
    pub os: String,
    pub port: u16,
    pub role: String,
    pub accepting_control: bool,
    pub auth_mode: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingControlRequest {
    pub request_id: String,
    pub device_id: String,
    pub alias: String,
    pub remote_ip: String,
    pub kind: String, // "control" | "mirror"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveHostSession {
    pub session_id: String,
    pub controller_alias: String,
    pub controller_ip: String,
    pub allow_input: bool,
    pub started_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveMirrorSession {
    pub session_id: String,
    pub presenter_alias: String,
    pub presenter_ip: String,
    pub started_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    Hello {
        device_id: String,
        alias: String,
        pin: Option<String>,
        #[serde(default)]
        mode: Option<String>, // "control" | "mirror"
    },
    MouseMove {
        x_norm: f64,
        y_norm: f64,
    },
    MouseButton {
        button: String,
        down: bool,
        x_norm: f64,
        y_norm: f64,
    },
    MouseScroll {
        delta_x: i32,
        delta_y: i32,
    },
    KeyEvent {
        code: String,
        key: String,
        down: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    Combo {
        keys: Vec<String>,
    },
    SetMonitor {
        index: usize,
    },
    SetQuality {
        quality: u8,
        max_width: u32,
        max_fps: u8,
    },
    SetClipboard {
        text: String,
    },
    GetClipboard,
    Ping {
        ts_ms: u64,
    },
    Disconnect,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    PendingApproval,
    Welcome {
        session_id: String,
        alias: String,
        monitors: Vec<MonitorInfo>,
        active_monitor: usize,
        allow_input: bool,
    },
    WelcomeMirror {
        session_id: String,
        alias: String,
    },
    Rejected {
        reason: String,
    },
    MonitorsChanged {
        monitors: Vec<MonitorInfo>,
        active_monitor: usize,
    },
    ClipboardData {
        text: String,
    },
    Pong {
        ts_ms: u64,
    },
    SessionEnded {
        reason: String,
    },
}

/// Encodes a video frame with a 19-byte big-endian header followed by JPEG payload.
pub fn encode_video_frame(
    monitor_idx: u16,
    width: u32,
    height: u32,
    seq: u64,
    jpeg: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAME_HEADER_LEN + jpeg.len());
    out.push(FRAME_KIND_VIDEO);
    out.extend_from_slice(&monitor_idx.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&seq.to_be_bytes());
    out.extend_from_slice(jpeg);
    out
}

/// Encodes a compact 6-byte cursor state packet (`[kind=0x02, x_u16, y_u16, flags]`).
pub fn encode_cursor_packet(x_norm: f64, y_norm: f64, visible: bool, clicking: bool) -> Vec<u8> {
    let x = (x_norm.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let y = (y_norm.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let mut flags = 0u8;
    if visible {
        flags |= 0x01;
    }
    if clicking {
        flags |= 0x02;
    }
    let mut out = Vec::with_capacity(CURSOR_PACKET_LEN);
    out.push(FRAME_KIND_CURSOR);
    out.extend_from_slice(&x.to_be_bytes());
    out.extend_from_slice(&y.to_be_bytes());
    out.push(flags);
    out
}

#[cfg(test)]
pub fn decode_cursor_packet(data: &[u8]) -> Option<(f64, f64, bool, bool)> {
    if data.len() != CURSOR_PACKET_LEN || data[0] != FRAME_KIND_CURSOR {
        return None;
    }
    let x = u16::from_be_bytes([data[1], data[2]]) as f64 / 65535.0;
    let y = u16::from_be_bytes([data[3], data[4]]) as f64 / 65535.0;
    let flags = data[5];
    Some((x, y, (flags & 0x01) != 0, (flags & 0x02) != 0))
}

/// Decodes a binary video frame header and returns `(monitor_idx, width, height, seq, jpeg_slice)`.
#[cfg(test)]
pub fn decode_video_frame(data: &[u8]) -> Option<(u16, u32, u32, u64, &[u8])> {
    if data.len() <= FRAME_HEADER_LEN || data[0] != FRAME_KIND_VIDEO {
        return None;
    }
    let monitor_idx = u16::from_be_bytes([data[1], data[2]]);
    let width = u32::from_be_bytes([data[3], data[4], data[5], data[6]]);
    let height = u32::from_be_bytes([data[7], data[8], data[9], data[10]]);
    let seq = u64::from_be_bytes([
        data[11], data[12], data[13], data[14], data[15], data[16], data[17], data[18],
    ]);
    Some((monitor_idx, width, height, seq, &data[FRAME_HEADER_LEN..]))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_video_frame() {
        let payload = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let encoded = encode_video_frame(2, 1920, 1080, 42, &payload);
        let (mon, w, h, seq, jpeg) = decode_video_frame(&encoded).expect("valid frame");
        assert_eq!(mon, 2);
        assert_eq!(w, 1920);
        assert_eq!(h, 1080);
        assert_eq!(seq, 42);
        assert_eq!(jpeg, payload.as_slice());
    }

    #[test]
    fn roundtrip_cursor_packet() {
        let pkt = encode_cursor_packet(0.25, 0.75, true, true);
        let (x, y, vis, click) = decode_cursor_packet(&pkt).expect("valid cursor");
        assert!((x - 0.25).abs() < 0.001);
        assert!((y - 0.75).abs() < 0.001);
        assert!(vis);
        assert!(click);
    }

    #[test]
    fn reject_short_or_wrong_kind_frame() {
        assert!(decode_video_frame(&[0x01, 0x00]).is_none());
        let mut bad = encode_video_frame(0, 800, 600, 1, &[1, 2, 3]);
        bad[0] = 0x99;
        assert!(decode_video_frame(&bad).is_none());
    }

    #[test]
    fn serialize_client_and_server_messages() {
        let msg = ClientMsg::MouseButton {
            button: "left".into(),
            down: true,
            x_norm: 0.5,
            y_norm: 0.25,
        };
        let json = serde_json::to_string(&msg).unwrap();
        let parsed: ClientMsg = serde_json::from_str(&json).unwrap();
        match parsed {
            ClientMsg::MouseButton { button, down, .. } => {
                assert_eq!(button, "left");
                assert!(down);
            }
            _ => panic!("unexpected variant"),
        }
    }
}
