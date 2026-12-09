export type RoleMode = "controller" | "controlled";
export type AuthMode = "manual" | "pin";
export type ThemeMode = "dark" | "light";

export interface AppConfig {
  device_id: string;
  alias: string;
  port: number;
  discovery_port: number;
  role: RoleMode;
  accepting_control: boolean;
  auth_mode: AuthMode;
  pin: string;
  allow_input: boolean;
  quality: number;
  max_width: number;
  max_fps: number;
  theme: ThemeMode;
}

export interface SelfDeviceInfo {
  config: AppConfig;
  os: string;
  local_ips: string[];
  version: string;
  relay_port: number;
}

export interface PeerInfo {
  device_id: string;
  alias: string;
  os: string;
  ip: string;
  port: number;
  role: string;
  accepting_control: boolean;
  auth_mode: AuthMode;
  version: string;
  last_seen_ms: number;
}

export interface MonitorInfo {
  index: number;
  name: string;
  width: number;
  height: number;
  x: number;
  y: number;
  is_primary: boolean;
}

export interface IncomingControlRequest {
  request_id: string;
  device_id: string;
  alias: string;
  remote_ip: string;
  kind: "control" | "mirror";
}

export interface ActiveHostSession {
  session_id: string;
  controller_alias: string;
  controller_ip: string;
  allow_input: boolean;
  started_at_ms: number;
}

export interface ActiveMirrorSession {
  session_id: string;
  presenter_alias: string;
  presenter_ip: string;
  started_at_ms: number;
}

export type ControllerEvent =
  | { status: "connecting"; target_ip: string; target_alias: string }
  | { status: "pending_approval"; target_alias: string }
  | {
      status: "connected";
      session_id: string;
      alias: string;
      monitors: MonitorInfo[];
      active_monitor: number;
      allow_input: boolean;
    }
  | {
      status: "mirror_started";
      session_id: string;
      alias: string;
      monitors: MonitorInfo[];
      active_monitor: number;
    }
  | { status: "monitors_changed"; monitors: MonitorInfo[]; active_monitor: number }
  | { status: "clipboard_data"; text: string }
  | { status: "latency"; rtt_ms: number }
  | { status: "disconnected"; reason: string };

export type ClientMsg =
  | { type: "mouse_move"; x_norm: number; y_norm: number }
  | {
      type: "mouse_button";
      button: "left" | "right" | "middle";
      down: boolean;
      x_norm: number;
      y_norm: number;
    }
  | { type: "mouse_scroll"; delta_x: number; delta_y: number }
  | {
      type: "key_event";
      code: string;
      key: string;
      down: boolean;
      ctrl: boolean;
      alt: boolean;
      shift: boolean;
      meta: boolean;
    }
  | { type: "combo"; keys: string[] }
  | { type: "set_monitor"; index: number }
  | { type: "set_quality"; quality: number; max_width: number; max_fps: number }
  | { type: "set_clipboard"; text: string }
  | { type: "get_clipboard" }
  | { type: "disconnect" };

export interface ParsedVideoFrame {
  monitorIdx: number;
  width: number;
  height: number;
  seq: number;
  jpeg: Uint8Array;
}

export interface ParsedCursorPacket {
  x_norm: number;
  y_norm: number;
  visible: boolean;
  clicking: boolean;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  has_update: boolean;
  release_name: string;
  notes: string;
  asset_name: string | null;
  asset_url: string | null;
  asset_size: number | null;
  html_url: string;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  percent: number;
}
