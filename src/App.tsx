import { useCallback, useEffect, useRef, useState } from "react";
import { Monitor, Radio, Send, Settings } from "lucide-react";
import {
  checkAppUpdate,
  connectToPeer,
  disconnectRemote,
  getActiveHostSession,
  getActiveMirrorSession,
  getPeers,
  getSelfInfo,
  installAppUpdate,
  onControllerEvent,
  onHostSessionChanged,
  onIncomingControlRequest,
  onMirrorSessionChanged,
  onPeersUpdated,
  onUpdateProgress,
  openLocalRelaySocket,
  probeManualPeer,
  readLocalClipboard,
  refreshDiscovery,
  regeneratePin,
  respondControlRequest,
  sendRemoteMsg,
  startMirrorToPeer,
  terminateHostSession,
  terminateMirrorSession,
  updateConfig,
  writeLocalClipboard,
  type LocalRelayHandle,
} from "./api";
import { ApprovalModal } from "./components/ApprovalModal";
import { ControlledView } from "./components/ControlledView";
import {
  ControllerView,
  type MirrorSendingState,
} from "./components/ControllerView";
import { MirrorViewerView } from "./components/MirrorViewerView";
import {
  RemoteSessionView,
  type RemoteSessionStats,
} from "./components/RemoteSessionView";
import { SettingsView } from "./components/SettingsView";
import type {
  ActiveHostSession,
  ActiveMirrorSession,
  AppConfig,
  ClientMsg,
  IncomingControlRequest,
  MonitorInfo,
  ParsedCursorPacket,
  ParsedVideoFrame,
  PeerInfo,
  UpdateInfo,
  UpdateProgress,
} from "./types";

type ActiveTab = "controller" | "controlled" | "settings";

interface ActiveRemoteState {
  sessionId: string;
  alias: string;
  monitors: MonitorInfo[];
  activeMonitor: number;
  allowInput: boolean;
}

export default function App() {
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [appVersion, setAppVersion] = useState("0.1.2");
  const [localIps, setLocalIps] = useState<string[]>([]);
  const [peers, setPeers] = useState<PeerInfo[]>([]);
  const [tab, setTab] = useState<ActiveTab>("controller");

  const [incomingRequest, setIncomingRequest] =
    useState<IncomingControlRequest | null>(null);
  const [activeHostSession, setActiveHostSession] =
    useState<ActiveHostSession | null>(null);
  const [activeMirrorSession, setActiveMirrorSession] =
    useState<ActiveMirrorSession | null>(null);

  const [connectingPeer, setConnectingPeer] = useState<PeerInfo | null>(null);
  const [connectionStatusText, setConnectionStatusText] = useState<
    string | null
  >(null);
  const [controllerError, setControllerError] = useState<string | null>(null);
  const [remoteSession, setRemoteSession] = useState<ActiveRemoteState | null>(
    null,
  );
  const [mirrorSending, setMirrorSending] =
    useState<MirrorSendingState | null>(null);
  const [rttMs, setRttMs] = useState<number | null>(null);

  // Imperative frame & cursor distribution + local loopback relay (zero React re-renders per frame)
  const frameListenersRef = useRef<Set<(frame: ParsedVideoFrame) => void>>(
    new Set(),
  );
  const cursorListenersRef = useRef<Set<(cursor: ParsedCursorPacket) => void>>(
    new Set(),
  );
  const relayRef = useRef<LocalRelayHandle | null>(null);
  const latestResolutionRef = useRef<string>("");
  const frameCountWindowRef = useRef(0);
  const byteCountWindowRef = useRef(0);
  const [stats, setStats] = useState<RemoteSessionStats>({
    fps: 0,
    kbps: 0,
    resolution: "",
  });

  // In-app updater state
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(
    null,
  );
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);

  const subscribeFrames = useCallback(
    (cb: (frame: ParsedVideoFrame) => void) => {
      frameListenersRef.current.add(cb);
      return () => {
        frameListenersRef.current.delete(cb);
      };
    },
    [],
  );

  const subscribeCursor = useCallback(
    (cb: (cursor: ParsedCursorPacket) => void) => {
      cursorListenersRef.current.add(cb);
      return () => {
        cursorListenersRef.current.delete(cb);
      };
    },
    [],
  );

  const sendFastMsg = useCallback((msg: ClientMsg) => {
    const sent = relayRef.current?.sendMsg(msg) ?? false;
    if (!sent) {
      void sendRemoteMsg(msg);
    }
  }, []);

  useEffect(() => {
    let mounted = true;
    const unlisteners: Array<() => void> = [];

    (async () => {
      const [selfInfo, initialPeers, hostSession, mirrorSession] =
        await Promise.all([
          getSelfInfo(),
          getPeers(),
          getActiveHostSession(),
          getActiveMirrorSession(),
        ]);
      if (!mounted) return;
      setConfig(selfInfo.config);
      setAppVersion(selfInfo.version);
      setLocalIps(selfInfo.local_ips);
      setPeers(initialPeers);
      setActiveHostSession(hostSession);
      setActiveMirrorSession(mirrorSession);
      if (selfInfo.config.role === "controlled") {
        setTab("controlled");
      }

      relayRef.current = openLocalRelaySocket(
        selfInfo.relay_port,
        (frame) => {
          frameCountWindowRef.current += 1;
          byteCountWindowRef.current += frame.jpeg.byteLength;
          latestResolutionRef.current = `${frame.width}x${frame.height}`;
          for (const listener of frameListenersRef.current) {
            listener(frame);
          }
        },
        (cursor) => {
          for (const listener of cursorListenersRef.current) {
            listener(cursor);
          }
        },
      );

      checkAppUpdate()
        .then((info) => {
          if (mounted) setUpdateInfo(info);
        })
        .catch(() => {
          // Ignore offline errors on startup
        });

      unlisteners.push(
        await onPeersUpdated((list) => {
          if (mounted) setPeers(list);
        }),
      );
      unlisteners.push(
        await onIncomingControlRequest((req) => {
          if (mounted) setIncomingRequest(req);
        }),
      );
      unlisteners.push(
        await onHostSessionChanged((sess) => {
          if (mounted) setActiveHostSession(sess);
        }),
      );
      unlisteners.push(
        await onMirrorSessionChanged((sess) => {
          if (mounted) {
            setActiveMirrorSession(sess);
          }
        }),
      );
      unlisteners.push(
        await onUpdateProgress((prog) => {
          if (mounted) setUpdateProgress(prog);
        }),
      );
      unlisteners.push(
        await onControllerEvent((evt) => {
          if (!mounted) return;
          switch (evt.status) {
            case "connecting":
              setConnectionStatusText(`Conectando a ${evt.target_alias}...`);
              break;
            case "pending_approval":
              setConnectionStatusText(
                `Aguardando ${evt.target_alias} aceitar a solicitação na tela...`,
              );
              break;
            case "connected":
              latestResolutionRef.current = "";
              frameCountWindowRef.current = 0;
              byteCountWindowRef.current = 0;
              setConnectingPeer(null);
              setConnectionStatusText(null);
              setControllerError(null);
              setMirrorSending(null);
              setRemoteSession({
                sessionId: evt.session_id,
                alias: evt.alias,
                monitors: evt.monitors,
                activeMonitor: evt.active_monitor,
                allowInput: evt.allow_input,
              });
              break;
            case "mirror_started":
              setConnectingPeer(null);
              setConnectionStatusText(null);
              setControllerError(null);
              setRemoteSession(null);
              setMirrorSending({
                sessionId: evt.session_id,
                targetAlias: evt.alias,
                monitors: evt.monitors,
                activeMonitor: evt.active_monitor,
              });
              break;
            case "monitors_changed":
              setRemoteSession((prev) =>
                prev
                  ? {
                      ...prev,
                      monitors: evt.monitors,
                      activeMonitor: evt.active_monitor,
                    }
                  : null,
              );
              break;
            case "clipboard_data":
              void writeLocalClipboard(evt.text);
              break;
            case "latency":
              setRttMs(evt.rtt_ms);
              break;
            case "disconnected":
              setConnectingPeer(null);
              setConnectionStatusText(null);
              setRemoteSession(null);
              setMirrorSending(null);
              setRttMs(null);
              latestResolutionRef.current = "";
              if (
                evt.reason &&
                evt.reason !== "Você desconectou da sessão."
              ) {
                setControllerError(evt.reason);
              }
              break;
          }
        }),
      );
    })();

    return () => {
      mounted = false;
      relayRef.current?.close();
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, []);

  useEffect(() => {
    if (!remoteSession) return;
    const timer = setInterval(() => {
      setStats({
        fps: frameCountWindowRef.current,
        kbps: Math.round(byteCountWindowRef.current / 1024),
        resolution: latestResolutionRef.current,
      });
      frameCountWindowRef.current = 0;
      byteCountWindowRef.current = 0;
    }, 1000);
    return () => clearInterval(timer);
  }, [remoteSession]);

  const handleUpdateConfig = useCallback(
    async (partial: Partial<AppConfig>) => {
      const next = await updateConfig(partial);
      setConfig(next);
    },
    [],
  );

  const handleSwitchTab = async (nextTab: ActiveTab) => {
    setTab(nextTab);
    if (nextTab === "controller" || nextTab === "controlled") {
      await handleUpdateConfig({ role: nextTab });
    }
  };

  const handleConnect = async (
    peer: PeerInfo,
    mode: "control" | "mirror",
    pin?: string,
  ) => {
    setControllerError(null);
    setConnectingPeer(peer);
    setConnectionStatusText(`Conectando a ${peer.alias}...`);
    try {
      if (mode === "mirror") {
        await startMirrorToPeer({
          ip: peer.ip,
          port: peer.port,
          alias: peer.alias,
          pin,
        });
      } else {
        await connectToPeer({
          ip: peer.ip,
          port: peer.port,
          alias: peer.alias,
          pin,
        });
      }
    } catch (err) {
      setConnectingPeer(null);
      setConnectionStatusText(null);
      setControllerError(String(err));
    }
  };

  const handleChangeMirrorMonitor = async (index: number) => {
    setMirrorSending((prev) =>
      prev ? { ...prev, activeMonitor: index } : null,
    );
    await sendRemoteMsg({ type: "set_monitor", index });
  };

  const handleRespondRequest = async (requestId: string, accept: boolean) => {
    setIncomingRequest(null);
    await respondControlRequest(requestId, accept);
  };

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateError(null);
    try {
      const info = await checkAppUpdate();
      setUpdateInfo(info);
    } catch (err) {
      setUpdateError(String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleInstallUpdate = async (assetUrl: string) => {
    setInstallingUpdate(true);
    setUpdateError(null);
    setUpdateProgress({ downloaded: 0, total: null, percent: 0 });
    try {
      await installAppUpdate(assetUrl);
    } catch (err) {
      setUpdateError(String(err));
      setInstallingUpdate(false);
    }
  };

  if (!config) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-[#FAF8F3] text-sm text-[#5D685B]">
        Iniciando LocalControl...
      </div>
    );
  }

  const isDark = config.theme === "dark";

  return (
    <div
      className={`flex min-h-screen flex-col transition-colors md:flex-row ${
        isDark
          ? "bg-[#111D16] text-[#F2EDE1]"
          : "bg-[#FAF8F3] text-[#17241C]"
      }`}
    >
      {/* Left Sidebar */}
      <aside
        className={`flex w-full shrink-0 flex-col justify-between border-b p-4 md:w-64 md:border-r md:border-b-0 ${
          isDark
            ? "border-[#223429] bg-[#0C1510] text-[#F2EDE1]"
            : "border-[#E3DCCB] bg-[#F2EDE1] text-[#17241C]"
        }`}
      >
        <div>
          <div className="mb-7 flex items-center gap-3 px-2 pt-1">
            <div
              className={`flex h-9 w-9 items-center justify-center rounded-lg border ${
                isDark
                  ? "border-[#324D3C] bg-[#223B2C] text-[#E6E1D3]"
                  : "border-[#1B3224] bg-[#1B3224] text-[#FAF8F3]"
              }`}
            >
              <Monitor className="h-4.5 w-4.5" />
            </div>
            <div>
              <h1 className="text-base font-semibold tracking-tight">
                LocalControl
              </h1>
              <p
                className={`text-[11px] ${
                  isDark ? "text-[#AEBCAE]" : "text-[#5E6A58]"
                }`}
              >
                Controle & Espelhamento
              </p>
            </div>
          </div>

          <nav className="flex gap-1.5 md:flex-col">
            <button
              onClick={() => void handleSwitchTab("controller")}
              className={`flex flex-1 items-center gap-3 rounded-lg px-3 py-2.5 text-sm font-medium transition ${
                tab === "controller"
                  ? isDark
                    ? "bg-[#607244] text-[#FAF7F0]"
                    : "bg-[#1B3224] text-[#FAF8F3]"
                  : isDark
                    ? "text-[#D4DCD1] hover:bg-[#233B2D]"
                    : "text-[#2E3C31] hover:bg-[#E7E0CE]"
              }`}
            >
              <Send className="h-4 w-4 shrink-0" />
              <div className="text-left">
                <div>Controlar / Espelhar</div>
                <div
                  className={`hidden text-[11px] font-normal md:block ${
                    tab === "controller"
                      ? isDark
                        ? "text-[#E5E9DB]"
                        : "text-[#C7D2C3]"
                      : isDark
                        ? "text-[#9AA999]"
                        : "text-[#657061]"
                  }`}
                >
                  Enviar ou assumir PC
                </div>
              </div>
            </button>

            <button
              onClick={() => void handleSwitchTab("controlled")}
              className={`flex flex-1 items-center gap-3 rounded-lg px-3 py-2.5 text-sm font-medium transition ${
                tab === "controlled"
                  ? isDark
                    ? "bg-[#607244] text-[#FAF7F0]"
                    : "bg-[#1B3224] text-[#FAF8F3]"
                  : isDark
                    ? "text-[#D4DCD1] hover:bg-[#233B2D]"
                    : "text-[#2E3C31] hover:bg-[#E7E0CE]"
              }`}
            >
              <Radio className="h-4 w-4 shrink-0" />
              <div className="text-left">
                <div>Receber Conexão</div>
                <div
                  className={`hidden text-[11px] font-normal md:block ${
                    tab === "controlled"
                      ? isDark
                        ? "text-[#E5E9DB]"
                        : "text-[#C7D2C3]"
                      : isDark
                        ? "text-[#9AA999]"
                        : "text-[#657061]"
                  }`}
                >
                  Modo Controlado / Tela
                </div>
              </div>
            </button>

            <button
              onClick={() => void handleSwitchTab("settings")}
              className={`flex flex-1 items-center justify-between gap-2 rounded-lg px-3 py-2.5 text-sm font-medium transition ${
                tab === "settings"
                  ? isDark
                    ? "bg-[#607244] text-[#FAF7F0]"
                    : "bg-[#1B3224] text-[#FAF8F3]"
                  : isDark
                    ? "text-[#D4DCD1] hover:bg-[#233B2D]"
                    : "text-[#2E3C31] hover:bg-[#E7E0CE]"
              }`}
            >
              <span className="flex items-center gap-3">
                <Settings className="h-4 w-4 shrink-0" />
                <span>Configurações</span>
              </span>
              {updateInfo?.has_update && (
                <span className="rounded-full bg-[#607244] px-2 py-0.5 text-[10px] font-semibold text-white">
                  Nova
                </span>
              )}
            </button>
          </nav>
        </div>

        <div
          className={`mt-4 hidden rounded-lg border p-3 text-xs md:block ${
            isDark
              ? "border-[#1F3025] bg-[#111D16]"
              : "border-[#DFD8C6] bg-white"
          }`}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="truncate font-medium">{config.alias}</span>
            <span
              className={`h-2 w-2 shrink-0 rounded-full ${
                config.accepting_control ? "bg-[#607244]" : "bg-[#9AA396]"
              }`}
            />
          </div>
          <p
            className={`mt-1 truncate font-mono text-[11px] ${
              isDark ? "text-[#AEBCAE]" : "text-[#5E6A58]"
            }`}
          >
            {localIps[0]
              ? `${localIps[0]}:${config.port}`
              : `Porta ${config.port}`}
          </p>
          <p
            className={`mt-1 text-[11px] ${
              isDark ? "text-[#C8D1B8]" : "text-[#4E5F37]"
            }`}
          >
            {activeHostSession
              ? `Em sessão: ${activeHostSession.controller_alias}`
              : config.accepting_control
                ? `Pronto na rede • v${appVersion}`
                : `Pausado • v${appVersion}`}
          </p>
        </div>
      </aside>

      {/* Main Workspace */}
      <main className="flex-1 overflow-y-auto p-6 md:p-10">
        <div className="mx-auto max-w-4xl">
          {tab === "controller" && (
            <ControllerView
              peers={peers}
              defaultPort={config.port}
              isDark={isDark}
              connectingPeer={connectingPeer}
              connectionStatusText={connectionStatusText}
              errorMsg={controllerError}
              mirrorSending={mirrorSending}
              rttMs={rttMs}
              onRefresh={refreshDiscovery}
              onProbeManual={probeManualPeer}
              onConnect={handleConnect}
              onCancelConnect={disconnectRemote}
              onSendMsg={sendRemoteMsg}
              onChangeMirrorMonitor={handleChangeMirrorMonitor}
            />
          )}

          {tab === "controlled" && (
            <ControlledView
              config={config}
              localIps={localIps}
              activeHostSession={activeHostSession}
              isDark={isDark}
              onUpdateConfig={handleUpdateConfig}
              onRegeneratePin={async () => {
                const updated = await regeneratePin();
                setConfig(updated);
              }}
              onTerminateSession={terminateHostSession}
            />
          )}

          {tab === "settings" && (
            <SettingsView
              config={config}
              appVersion={appVersion}
              isDark={isDark}
              updateInfo={updateInfo}
              updateProgress={updateProgress}
              checkingUpdate={checkingUpdate}
              installingUpdate={installingUpdate}
              updateError={updateError}
              onUpdateConfig={handleUpdateConfig}
              onCheckUpdate={handleCheckUpdate}
              onInstallUpdate={handleInstallUpdate}
            />
          )}
        </div>
      </main>

      {incomingRequest && (
        <ApprovalModal
          request={incomingRequest}
          isDark={isDark}
          onRespond={handleRespondRequest}
        />
      )}

      {remoteSession && (
        <RemoteSessionView
          alias={remoteSession.alias}
          monitors={remoteSession.monitors}
          activeMonitor={remoteSession.activeMonitor}
          allowInput={remoteSession.allowInput}
          rttMs={rttMs}
          subscribeFrames={subscribeFrames}
          stats={stats}
          onSendMsg={sendFastMsg}
          onDisconnect={disconnectRemote}
          onSendLocalClipboard={async () => {
            const text = await readLocalClipboard();
            sendFastMsg({ type: "set_clipboard", text });
          }}
          onPullRemoteClipboard={async () => {
            sendFastMsg({ type: "get_clipboard" });
          }}
        />
      )}

      {activeMirrorSession && (
        <MirrorViewerView
          presenterAlias={activeMirrorSession.presenter_alias}
          presenterIp={activeMirrorSession.presenter_ip}
          subscribeFrames={subscribeFrames}
          subscribeCursor={subscribeCursor}
          onCloseMirror={terminateMirrorSession}
        />
      )}
    </div>
  );
}
