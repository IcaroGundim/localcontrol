import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  ActiveHostSession,
  ActiveMirrorSession,
  AppConfig,
  ClientMsg,
  ControllerEvent,
  IncomingControlRequest,
  ParsedVideoFrame,
  PeerInfo,
  SelfDeviceInfo,
  UpdateInfo,
  UpdateProgress,
} from "./types";

const FRAME_KIND_VIDEO = 0x01;
const FRAME_HEADER_LEN = 19;

export function parseVideoFrame(buffer: ArrayBuffer): ParsedVideoFrame | null {
  if (buffer.byteLength <= FRAME_HEADER_LEN) return null;
  const view = new DataView(buffer);
  if (view.getUint8(0) !== FRAME_KIND_VIDEO) return null;
  const monitorIdx = view.getUint16(1, false);
  const width = view.getUint32(3, false);
  const height = view.getUint32(7, false);
  const high = view.getUint32(11, false);
  const low = view.getUint32(15, false);
  const seq = high * 0x100000000 + low;
  const jpeg = new Uint8Array(buffer, FRAME_HEADER_LEN);
  return { monitorIdx, width, height, seq, jpeg };
}

export async function getSelfInfo(): Promise<SelfDeviceInfo> {
  return invoke("get_self_info");
}

export async function updateConfig(partial: Partial<AppConfig>): Promise<AppConfig> {
  return invoke("update_config", {
    alias: partial.alias,
    role: partial.role,
    acceptingControl: partial.accepting_control,
    authMode: partial.auth_mode,
    pin: partial.pin,
    allowInput: partial.allow_input,
    quality: partial.quality,
    maxWidth: partial.max_width,
    maxFps: partial.max_fps,
    theme: partial.theme,
  });
}

export async function regeneratePin(): Promise<AppConfig> {
  return invoke("regenerate_pin");
}

export async function getPeers(): Promise<PeerInfo[]> {
  return invoke("get_peers");
}

export async function refreshDiscovery(): Promise<void> {
  return invoke("refresh_discovery");
}

export async function probeManualPeer(ip: string, port?: number): Promise<PeerInfo> {
  return invoke("probe_manual_peer", { ip, port });
}

export async function respondControlRequest(
  requestId: string,
  accept: boolean,
): Promise<void> {
  return invoke("respond_control_request", { requestId, accept });
}

export async function getActiveHostSession(): Promise<ActiveHostSession | null> {
  return invoke("get_active_host_session");
}

export async function terminateHostSession(): Promise<void> {
  return invoke("terminate_host_session");
}

export async function registerMirrorChannel(
  onFrame: (frame: ParsedVideoFrame) => void,
): Promise<void> {
  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (buf) => {
    const parsed = parseVideoFrame(buf);
    if (parsed) {
      onFrame(parsed);
    }
  };
  return invoke("register_mirror_channel", { onFrame: channel });
}

export async function getActiveMirrorSession(): Promise<ActiveMirrorSession | null> {
  return invoke("get_active_mirror_session");
}

export async function terminateMirrorSession(): Promise<void> {
  return invoke("terminate_mirror_session");
}

export async function connectToPeer(
  params: {
    ip: string;
    port: number;
    alias: string;
    pin?: string;
  },
  onFrame: (frame: ParsedVideoFrame) => void,
): Promise<void> {
  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (buf) => {
    const parsed = parseVideoFrame(buf);
    if (parsed) {
      onFrame(parsed);
    }
  };
  return invoke("connect_to_peer", {
    ip: params.ip,
    port: params.port,
    alias: params.alias,
    pin: params.pin ?? null,
    onFrame: channel,
  });
}

export async function startMirrorToPeer(params: {
  ip: string;
  port: number;
  alias: string;
  pin?: string;
}): Promise<void> {
  return invoke("start_mirror_to_peer", {
    ip: params.ip,
    port: params.port,
    alias: params.alias,
    pin: params.pin ?? null,
  });
}

export async function disconnectRemote(): Promise<void> {
  return invoke("disconnect_remote");
}

export async function sendRemoteMsg(msg: ClientMsg): Promise<void> {
  return invoke("send_remote_msg", { msg });
}

export async function readLocalClipboard(): Promise<string> {
  return invoke("read_local_clipboard");
}

export async function writeLocalClipboard(text: string): Promise<void> {
  return invoke("write_local_clipboard", { text });
}

export async function checkAppUpdate(repo?: string): Promise<UpdateInfo> {
  return invoke("check_app_update", { repo: repo ?? null });
}

export async function installAppUpdate(assetUrl: string): Promise<void> {
  return invoke("install_app_update", { assetUrl });
}

export function onPeersUpdated(cb: (peers: PeerInfo[]) => void): Promise<UnlistenFn> {
  return listen<PeerInfo[]>("peers-updated", (e) => cb(e.payload));
}

export function onIncomingControlRequest(
  cb: (req: IncomingControlRequest) => void,
): Promise<UnlistenFn> {
  return listen<IncomingControlRequest>("incoming-control-request", (e) =>
    cb(e.payload),
  );
}

export function onHostSessionChanged(
  cb: (session: ActiveHostSession | null) => void,
): Promise<UnlistenFn> {
  return listen<ActiveHostSession | null>("host-session-changed", (e) =>
    cb(e.payload),
  );
}

export function onMirrorSessionChanged(
  cb: (session: ActiveMirrorSession | null) => void,
): Promise<UnlistenFn> {
  return listen<ActiveMirrorSession | null>("mirror-session-changed", (e) =>
    cb(e.payload),
  );
}

export function onControllerEvent(
  cb: (evt: ControllerEvent) => void,
): Promise<UnlistenFn> {
  return listen<ControllerEvent>("controller-event", (e) => cb(e.payload));
}

export function onUpdateProgress(
  cb: (prog: UpdateProgress) => void,
): Promise<UnlistenFn> {
  return listen<UpdateProgress>("update-progress", (e) => cb(e.payload));
}
