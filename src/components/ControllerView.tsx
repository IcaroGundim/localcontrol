import { useState } from "react";
import {
  Cast,
  Laptop,
  Lock,
  Monitor,
  PhoneOff,
  RefreshCw,
  Search,
  ShieldCheck,
  Sliders,
} from "lucide-react";
import type { ClientMsg, MonitorInfo, PeerInfo } from "../types";

export interface MirrorSendingState {
  sessionId: string;
  targetAlias: string;
  monitors: MonitorInfo[];
  activeMonitor: number;
}

interface ControllerViewProps {
  peers: PeerInfo[];
  defaultPort: number;
  isDark: boolean;
  connectingPeer: PeerInfo | null;
  connectionStatusText: string | null;
  errorMsg: string | null;
  mirrorSending: MirrorSendingState | null;
  rttMs: number | null;
  onRefresh: () => Promise<void>;
  onProbeManual: (ip: string, port?: number) => Promise<PeerInfo>;
  onConnect: (
    peer: PeerInfo,
    mode: "control" | "mirror",
    pin?: string,
  ) => Promise<void>;
  onCancelConnect: () => Promise<void>;
  onSendMsg: (msg: ClientMsg) => Promise<void>;
  onChangeMirrorMonitor: (index: number) => Promise<void>;
}

const MIRROR_QUALITY_PRESETS = [
  { id: "ultra", label: "Ultra (50% • 60 FPS)", quality: 50, max_width: 1280, max_fps: 60 },
  { id: "fast", label: "Fluida (55% • 45 FPS)", quality: 55, max_width: 1280, max_fps: 45 },
  {
    id: "balanced",
    label: "Balanceada (65% • 30 FPS)",
    quality: 65,
    max_width: 1280,
    max_fps: 30,
  },
  { id: "sharp", label: "Nítida (75% • 1600px)", quality: 75, max_width: 1600, max_fps: 24 },
  { id: "high", label: "Nativa (88% • 20 FPS)", quality: 88, max_width: 0, max_fps: 20 },
];

function osLabel(os: string): string {
  switch (os) {
    case "windows":
      return "Windows";
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    default:
      return os;
  }
}

export function ControllerView({
  peers,
  defaultPort,
  isDark,
  connectingPeer,
  connectionStatusText,
  errorMsg,
  mirrorSending,
  rttMs,
  onRefresh,
  onProbeManual,
  onConnect,
  onCancelConnect,
  onSendMsg,
  onChangeMirrorMonitor,
}: ControllerViewProps) {
  const [refreshing, setRefreshing] = useState(false);
  const [manualIp, setManualIp] = useState("");
  const [manualPort, setManualPort] = useState(String(defaultPort));
  const [manualMode, setManualMode] = useState<"control" | "mirror">("control");
  const [probing, setProbing] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(null);

  const [pinModal, setPinModal] = useState<{
    peer: PeerInfo;
    mode: "control" | "mirror";
  } | null>(null);
  const [pinInput, setPinInput] = useState("");
  const [mirrorPreset, setMirrorPreset] = useState("balanced");

  const surface = isDark
    ? "bg-[#18271E] border-[#293D31]"
    : "bg-white border-[#E0D9C8]";
  const subText = isDark ? "text-[#A3B0A1]" : "text-[#5D685B]";
  const inputBg = isDark
    ? "bg-[#111D16] border-[#2C4134] text-[#F2EDE1] placeholder:text-[#6E7D6F]"
    : "bg-[#FAF7F0] border-[#D8D0BE] text-[#17241C] placeholder:text-[#868F82]";
  const divider = isDark ? "border-[#26382C]" : "border-[#ECE6D8]";

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await onRefresh();
    } finally {
      setTimeout(() => setRefreshing(false), 400);
    }
  };

  const handleManualConnect = async (e: React.FormEvent) => {
    e.preventDefault();
    setProbeError(null);
    const trimmed = manualIp.trim();
    if (!trimmed) {
      setProbeError("Informe o endereço IP do computador remoto.");
      return;
    }
    setProbing(true);
    try {
      const parsedPort = Number(manualPort) || defaultPort;
      const peer = await onProbeManual(trimmed, parsedPort);
      await initiateSession(peer, manualMode);
    } catch (err) {
      setProbeError(String(err));
    } finally {
      setProbing(false);
    }
  };

  const initiateSession = async (
    peer: PeerInfo,
    mode: "control" | "mirror",
  ) => {
    if (!peer.accepting_control) return;
    if (peer.auth_mode === "pin") {
      setPinInput("");
      setPinModal({ peer, mode });
    } else {
      await onConnect(peer, mode);
    }
  };

  const submitPin = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!pinModal) return;
    const { peer, mode } = pinModal;
    setPinModal(null);
    await onConnect(peer, mode, pinInput.trim());
  };

  const handleMirrorPreset = async (id: string) => {
    setMirrorPreset(id);
    const found = MIRROR_QUALITY_PRESETS.find((p) => p.id === id);
    if (found) {
      await onSendMsg({
        type: "set_quality",
        quality: found.quality,
        max_width: found.max_width,
        max_fps: found.max_fps,
      });
    }
  };

  const busy = Boolean(connectingPeer) || Boolean(mirrorSending);

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h2 className="text-2xl font-semibold tracking-tight">
            Controlar ou espelhar na rede
          </h2>
          <p className={`mt-1 text-sm ${subText}`}>
            Assuma o controle de outro PC ou espelhe a sua própria tela mantendo
            você no controle.
          </p>
        </div>

        <button
          onClick={handleRefresh}
          className={`inline-flex items-center gap-2 rounded-lg border px-3.5 py-2 text-sm font-medium transition ${
            isDark
              ? "border-[#2E4436] bg-[#1F3226] text-[#F2EDE1] hover:bg-[#273E2F]"
              : "border-[#D6CEBC] bg-white text-[#1B3224] hover:bg-[#FAF7F0]"
          }`}
        >
          <RefreshCw
            className={`h-4 w-4 text-[#607244] ${refreshing ? "animate-spin" : ""}`}
          />
          Atualizar rede
        </button>
      </div>

      {/* Active Outgoing Mirror Card (I am presenting my screen, I stay in control) */}
      {mirrorSending && (
        <div
          className={`rounded-xl border p-5 ${
            isDark
              ? "border-[#455B3B] bg-[#1B2B1E]"
              : "border-[#BAC6A6] bg-[#EEF1E4]"
          }`}
        >
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-center gap-3">
              <div
                className={`flex h-10 w-10 items-center justify-center rounded-lg ${
                  isDark
                    ? "bg-[#2C412A] text-[#C8D6AA]"
                    : "bg-white text-[#4E5F37]"
                }`}
              >
                <Cast className="h-5 w-5" />
              </div>
              <div>
                <h3 className="text-sm font-semibold">
                  Espelhando sua tela para {mirrorSending.targetAlias}
                </h3>
                <p className={`text-xs ${subText}`}>
                  Modo apresentação ativo — somente você controla o seu mouse e
                  teclado
                  {rttMs !== null ? ` • ${rttMs} ms` : ""}
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {mirrorSending.monitors.length > 1 && (
                <select
                  value={mirrorSending.activeMonitor}
                  onChange={(e) =>
                    void onChangeMirrorMonitor(Number(e.target.value))
                  }
                  className={`rounded-lg border px-2.5 py-1.5 text-xs outline-none ${inputBg}`}
                >
                  {mirrorSending.monitors.map((m) => (
                    <option key={m.index} value={m.index}>
                      Tela {m.index + 1} ({m.width}x{m.height})
                    </option>
                  ))}
                </select>
              )}

              <div className="flex items-center gap-1 rounded-lg border border-[#D4CCB9] bg-white px-2 py-1 text-[#17241C]">
                <Sliders className="h-3.5 w-3.5 text-[#607244]" />
                <select
                  value={mirrorPreset}
                  onChange={(e) => void handleMirrorPreset(e.target.value)}
                  className="bg-transparent text-xs outline-none"
                >
                  {MIRROR_QUALITY_PRESETS.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.label}
                    </option>
                  ))}
                </select>
              </div>

              <button
                onClick={onCancelConnect}
                className="inline-flex items-center gap-1.5 rounded-lg bg-[#A84436] px-3.5 py-1.5 text-xs font-medium text-white hover:bg-[#92382B]"
              >
                <PhoneOff className="h-3.5 w-3.5" />
                Parar espelhamento
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Direct IP Connection Card */}
      <div className={`rounded-xl border p-4 ${surface}`}>
        <form
          onSubmit={handleManualConnect}
          className="flex flex-wrap items-center gap-2.5"
        >
          <div className="relative min-w-[200px] flex-1">
            <Search
              className={`pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 ${subText}`}
            />
            <input
              type="text"
              value={manualIp}
              onChange={(e) => setManualIp(e.target.value)}
              placeholder="Conectar por IP (ex: 192.168.1.45)"
              className={`w-full rounded-lg border py-2 pr-3 pl-9 text-sm outline-none focus:border-[#607244] ${inputBg}`}
            />
          </div>
          <input
            type="number"
            value={manualPort}
            onChange={(e) => setManualPort(e.target.value)}
            placeholder="Porta"
            className={`w-22 rounded-lg border px-3 py-2 font-mono text-sm outline-none focus:border-[#607244] ${inputBg}`}
          />
          <select
            value={manualMode}
            onChange={(e) =>
              setManualMode(e.target.value as "control" | "mirror")
            }
            className={`rounded-lg border px-3 py-2 text-sm outline-none focus:border-[#607244] ${inputBg}`}
          >
            <option value="control">Controlar destino</option>
            <option value="mirror">Espelhar minha tela</option>
          </select>
          <button
            type="submit"
            disabled={probing || busy}
            className={`rounded-lg px-4 py-2 text-sm font-medium transition disabled:opacity-50 ${
              isDark
                ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                : "bg-[#1B3224] text-white hover:bg-[#254330]"
            }`}
          >
            {probing ? "Buscando..." : "Conectar"}
          </button>
        </form>

        {probeError && (
          <div
            className={`mt-3 rounded-lg border px-3.5 py-2.5 text-sm ${
              isDark
                ? "border-[#683731] bg-[#311C1A] text-[#E6A39B]"
                : "border-[#E3C1BC] bg-[#FBF2F0] text-[#963B2F]"
            }`}
          >
            {probeError}
          </div>
        )}
        {errorMsg && (
          <div
            className={`mt-3 rounded-lg border px-3.5 py-2.5 text-sm ${
              isDark
                ? "border-[#683731] bg-[#311C1A] text-[#E6A39B]"
                : "border-[#E3C1BC] bg-[#FBF2F0] text-[#963B2F]"
            }`}
          >
            {errorMsg}
          </div>
        )}
      </div>

      {/* Pending Connection Banner */}
      {connectingPeer && (
        <div
          className={`flex items-center justify-between gap-4 rounded-xl border p-4 ${
            isDark
              ? "border-[#3B5239] bg-[#1E2E20]"
              : "border-[#C8D1B8] bg-[#EEF1E4]"
          }`}
        >
          <div>
            <p className="text-sm font-medium">
              {connectionStatusText || `Conectando a ${connectingPeer.alias}...`}
            </p>
            <p className={`mt-0.5 font-mono text-xs ${subText}`}>
              {connectingPeer.ip}:{connectingPeer.port}
            </p>
          </div>
          <button
            onClick={onCancelConnect}
            className={`rounded-lg border px-3 py-1.5 text-xs font-medium transition ${
              isDark
                ? "border-[#384F3C] bg-[#162319] text-[#EAE5D5] hover:bg-[#223526]"
                : "border-[#C5CEB4] bg-white text-[#1B3224] hover:bg-[#FAF7F0]"
            }`}
          >
            Cancelar
          </button>
        </div>
      )}

      {/* Discovered LAN Peers */}
      {peers.length === 0 ? (
        <div
          className={`flex flex-col items-center justify-center rounded-xl border border-dashed py-16 text-center ${
            isDark
              ? "border-[#2D4235] bg-[#15221A]"
              : "border-[#D7CFBD] bg-white"
          }`}
        >
          <div
            className={`mb-3.5 flex h-12 w-12 items-center justify-center rounded-xl border ${
              isDark
                ? "border-[#2E4436] bg-[#1C2D22] text-[#8DA069]"
                : "border-[#DDD5C3] bg-[#FAF7F0] text-[#5E7043]"
            }`}
          >
            <Monitor className="h-5 w-5" />
          </div>
          <h3 className="text-base font-medium">
            Nenhum computador detectado na rede
          </h3>
          <p className={`mt-1 max-w-md text-sm ${subText}`}>
            Abra o LocalControl no outro computador conectado à mesma rede local
            ou informe o IP manualmente acima.
          </p>
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
          {peers.map((peer) => {
            const ready = peer.accepting_control;
            return (
              <div
                key={peer.device_id}
                className={`flex flex-col justify-between rounded-xl border p-5 transition ${surface} ${
                  ready ? "" : "opacity-65"
                }`}
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex items-center gap-3">
                    <div
                      className={`flex h-10 w-10 items-center justify-center rounded-lg border ${
                        isDark
                          ? "border-[#2C4234] bg-[#121F17] text-[#9BAE78]"
                          : "border-[#E3DCCB] bg-[#FAF7F0] text-[#1B3224]"
                      }`}
                    >
                      <Laptop className="h-5 w-5" />
                    </div>
                    <div>
                      <div className="flex items-center gap-2">
                        <h3 className="font-semibold">{peer.alias}</h3>
                        <span
                          className={`rounded px-1.5 py-0.5 text-[11px] font-medium ${
                            isDark
                              ? "bg-[#213227] text-[#B7C3B4]"
                              : "bg-[#EFEAE0] text-[#4C5649]"
                          }`}
                        >
                          {osLabel(peer.os)}
                        </span>
                      </div>
                      <p className={`mt-0.5 font-mono text-xs ${subText}`}>
                        {peer.ip}:{peer.port}
                      </p>
                    </div>
                  </div>

                  <span
                    className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium ${
                      ready
                        ? isDark
                          ? "bg-[#233524] text-[#B9CC95]"
                          : "bg-[#EDF1E4] text-[#45562E]"
                        : isDark
                          ? "bg-[#242C26] text-[#8E968D]"
                          : "bg-[#EFEAE0] text-[#6E746B]"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        ready ? "bg-[#607244]" : "bg-[#8E968D]"
                      }`}
                    />
                    {ready ? "Disponível" : "Indisponível"}
                  </span>
                </div>

                <div
                  className={`mt-4 flex flex-wrap items-center justify-between gap-2.5 border-t pt-4 ${divider}`}
                >
                  <div className={`flex items-center gap-1.5 text-xs ${subText}`}>
                    {peer.auth_mode === "pin" ? (
                      <>
                        <Lock className="h-3.5 w-3.5 text-[#7B6B3B]" />
                        <span>PIN</span>
                      </>
                    ) : (
                      <>
                        <ShieldCheck className="h-3.5 w-3.5 text-[#607244]" />
                        <span>Aprovação</span>
                      </>
                    )}
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      disabled={!ready || busy}
                      onClick={() => initiateSession(peer, "mirror")}
                      title="Enviar a sua tela para este computador (somente você controla)"
                      className={`inline-flex items-center gap-1.5 rounded-lg border px-3 py-1.5 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-40 ${
                        isDark
                          ? "border-[#394F39] bg-[#1D2D21] text-[#D7E0C8] hover:bg-[#273B2C]"
                          : "border-[#C7D0B6] bg-[#F5F7F0] text-[#3E4F28] hover:bg-[#EBF0E1]"
                      }`}
                    >
                      <Cast className="h-3.5 w-3.5" />
                      Espelhar minha tela
                    </button>

                    <button
                      disabled={!ready || busy}
                      onClick={() => initiateSession(peer, "control")}
                      className={`rounded-lg px-3.5 py-1.5 text-xs font-medium transition disabled:cursor-not-allowed disabled:opacity-40 ${
                        isDark
                          ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                          : "bg-[#1B3224] text-white hover:bg-[#254330]"
                      }`}
                    >
                      Controlar
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* PIN Modal */}
      {pinModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-[2px]">
          <form
            onSubmit={submitPin}
            className={`w-full max-w-sm rounded-xl border p-6 shadow-xl ${
              isDark
                ? "border-[#2D4235] bg-[#18271E] text-[#F2EDE1]"
                : "border-[#D8D0BE] bg-white text-[#17241C]"
            }`}
          >
            <div className="mb-4 flex items-center gap-3">
              <div
                className={`flex h-10 w-10 items-center justify-center rounded-lg ${
                  isDark
                    ? "bg-[#233524] text-[#C6D4A8]"
                    : "bg-[#EFEAE0] text-[#1B3224]"
                }`}
              >
                <Lock className="h-5 w-5" />
              </div>
              <div>
                <h3 className="font-semibold">Digite o PIN de acesso</h3>
                <p className={`text-xs ${subText}`}>
                  {pinModal.mode === "mirror"
                    ? `Espelhar para ${pinModal.peer.alias}`
                    : `Controlar ${pinModal.peer.alias}`}{" "}
                  ({pinModal.peer.ip})
                </p>
              </div>
            </div>

            <input
              type="password"
              inputMode="numeric"
              autoFocus
              value={pinInput}
              onChange={(e) => setPinInput(e.target.value)}
              placeholder="PIN de 6 dígitos"
              className={`w-full rounded-lg border px-4 py-2.5 text-center font-mono text-lg tracking-widest outline-none focus:border-[#607244] ${inputBg}`}
            />

            <div className="mt-5 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setPinModal(null)}
                className={`rounded-lg border px-4 py-2 text-sm font-medium ${
                  isDark
                    ? "border-[#2E4436] bg-[#132018] text-[#D8D3C5] hover:bg-[#1E3024]"
                    : "border-[#D8D0BE] bg-[#FAF7F0] text-[#4C5649] hover:bg-[#EFEAE0]"
                }`}
              >
                Cancelar
              </button>
              <button
                type="submit"
                disabled={pinInput.trim().length < 4}
                className={`rounded-lg px-5 py-2 text-sm font-medium disabled:opacity-40 ${
                  isDark
                    ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                    : "bg-[#1B3224] text-white hover:bg-[#254330]"
                }`}
              >
                Conectar
              </button>
            </div>
          </form>
        </div>
      )}
    </div>
  );
}
