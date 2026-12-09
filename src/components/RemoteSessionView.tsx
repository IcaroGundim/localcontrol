import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ClipboardCopy,
  ClipboardPaste,
  Keyboard,
  Maximize2,
  Minimize2,
  Monitor,
  MousePointer,
  PhoneOff,
  Sliders,
} from "lucide-react";
import type { ClientMsg, MonitorInfo, ParsedVideoFrame } from "../types";

export interface RemoteSessionStats {
  fps: number;
  kbps: number;
  resolution: string;
}

interface RemoteSessionViewProps {
  alias: string;
  monitors: MonitorInfo[];
  activeMonitor: number;
  allowInput: boolean;
  rttMs: number | null;
  subscribeFrames: (cb: (frame: ParsedVideoFrame) => void) => () => void;
  stats: RemoteSessionStats;
  onSendMsg: (msg: ClientMsg) => void;
  onDisconnect: () => Promise<void>;
  onSendLocalClipboard: () => Promise<void>;
  onPullRemoteClipboard: () => Promise<void>;
}

const QUALITY_PRESETS = [
  { id: "fast", label: "Fluida (45% • 35 FPS)", quality: 45, max_width: 1280, max_fps: 35 },
  {
    id: "balanced",
    label: "Balanceada (65% • 30 FPS)",
    quality: 65,
    max_width: 1280,
    max_fps: 30,
  },
  {
    id: "sharp",
    label: "Nítida (75% • 1600px)",
    quality: 75,
    max_width: 1600,
    max_fps: 24,
  },
  { id: "high", label: "Nativa (88% • 20 FPS)", quality: 88, max_width: 0, max_fps: 20 },
];

export function RemoteSessionView({
  alias,
  monitors,
  activeMonitor,
  allowInput,
  rttMs,
  subscribeFrames,
  stats,
  onSendMsg,
  onDisconnect,
  onSendLocalClipboard,
  onPullRemoteClipboard,
}: RemoteSessionViewProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const lastMoveSentRef = useRef<number>(0);

  const [hasFirstFrame, setHasFirstFrame] = useState(false);
  const [inputEnabled, setInputEnabled] = useState(allowInput);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [presetId, setPresetId] = useState("balanced");
  const [clipboardFeedback, setClipboardFeedback] = useState<string | null>(
    null,
  );

  // Zero-React-rerender imperative canvas frame pipeline
  useEffect(() => {
    let disposed = false;
    let decoding = false;
    let pending: ParsedVideoFrame | null = null;
    let firstSeen = false;

    const pump = () => {
      if (disposed || decoding || !pending) return;
      const frame = pending;
      pending = null;
      decoding = true;

      const blob = new Blob([frame.jpeg as Uint8Array<ArrayBuffer>], {
        type: "image/jpeg",
      });
      createImageBitmap(blob)
        .then((bitmap) => {
          if (disposed) {
            bitmap.close();
            return;
          }
          const canvas = canvasRef.current;
          if (canvas) {
            if (
              canvas.width !== bitmap.width ||
              canvas.height !== bitmap.height
            ) {
              canvas.width = bitmap.width;
              canvas.height = bitmap.height;
            }
            const ctx = canvas.getContext("2d", { alpha: false });
            if (ctx) {
              ctx.drawImage(bitmap, 0, 0);
            }
          }
          bitmap.close();
          if (!firstSeen) {
            firstSeen = true;
            setHasFirstFrame(true);
          }
        })
        .catch(() => {
          // ignore transient decode error
        })
        .finally(() => {
          decoding = false;
          if (pending && !disposed) {
            pump();
          }
        });
    };

    const unsub = subscribeFrames((frame) => {
      pending = frame;
      pump();
    });

    return () => {
      disposed = true;
      unsub();
    };
  }, [subscribeFrames]);

  useEffect(() => {
    stageRef.current?.focus();
  }, []);

  const toggleFullscreen = async () => {
    try {
      const win = getCurrentWindow();
      const next = !isFullscreen;
      await win.setFullscreen(next);
      setIsFullscreen(next);
    } catch {
      // ignore
    }
  };

  const handleDisconnect = async () => {
    if (isFullscreen) {
      try {
        await getCurrentWindow().setFullscreen(false);
      } catch {
        // ignore
      }
    }
    await onDisconnect();
  };

  const normalizedPoint = (
    e: React.MouseEvent<HTMLCanvasElement>,
  ): { x_norm: number; y_norm: number } | null => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const x = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
    const y = Math.min(1, Math.max(0, (e.clientY - rect.top) / rect.height));
    return { x_norm: x, y_norm: y };
  };

  const mouseButtonName = (
    btn: number,
  ): "left" | "right" | "middle" | null => {
    if (btn === 0) return "left";
    if (btn === 1) return "middle";
    if (btn === 2) return "right";
    return null;
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!allowInput || !inputEnabled) return;
    const now = performance.now();
    if (now - lastMoveSentRef.current < 12) return;
    const pt = normalizedPoint(e);
    if (!pt) return;
    lastMoveSentRef.current = now;
    onSendMsg({ type: "mouse_move", ...pt });
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    stageRef.current?.focus();
    if (!allowInput || !inputEnabled) return;
    const button = mouseButtonName(e.button);
    const pt = normalizedPoint(e);
    if (!button || !pt) return;
    e.preventDefault();
    onSendMsg({ type: "mouse_button", button, down: true, ...pt });
  };

  const handleMouseUp = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!allowInput || !inputEnabled) return;
    const button = mouseButtonName(e.button);
    const pt = normalizedPoint(e);
    if (!button || !pt) return;
    e.preventDefault();
    onSendMsg({ type: "mouse_button", button, down: false, ...pt });
  };

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    if (!allowInput || !inputEnabled) return;
    e.preventDefault();
    onSendMsg({
      type: "mouse_scroll",
      delta_x: Math.round(e.deltaX),
      delta_y: Math.round(-e.deltaY),
    });
  };

  const handleKey = (down: boolean) => (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (!allowInput || !inputEnabled) return;
    if (down && e.ctrlKey && e.altKey && e.shiftKey && e.code === "KeyQ") {
      e.preventDefault();
      setInputEnabled(false);
      return;
    }
    e.preventDefault();
    e.stopPropagation();

    const altGraph = e.getModifierState("AltGraph");
    if (e.key === "AltGraph" || (altGraph && e.code === "AltRight")) {
      return;
    }
    const isAltGrChar = altGraph && e.key.length === 1;

    onSendMsg({
      type: "key_event",
      code: e.code,
      key: e.key,
      down,
      ctrl: isAltGrChar ? false : e.ctrlKey,
      alt: isAltGrChar ? false : e.altKey,
      shift: e.shiftKey,
      meta: e.metaKey,
    });
  };

  const changePreset = (id: string) => {
    setPresetId(id);
    const found = QUALITY_PRESETS.find((p) => p.id === id);
    if (found) {
      onSendMsg({
        type: "set_quality",
        quality: found.quality,
        max_width: found.max_width,
        max_fps: found.max_fps,
      });
    }
  };

  const showToast = (msg: string) => {
    setClipboardFeedback(msg);
    setTimeout(() => setClipboardFeedback(null), 1800);
  };

  return (
    <div
      ref={stageRef}
      tabIndex={0}
      onKeyDown={handleKey(true)}
      onKeyUp={handleKey(false)}
      className="fixed inset-0 z-40 flex flex-col bg-[#F5F1E8] text-[#17241C] outline-none"
    >
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-[#DFD8C6] bg-[#FAF8F3] px-3 py-2 text-xs">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-2">
            <span className="h-2 w-2 rounded-full bg-[#607244]" />
            <span className="text-sm font-semibold">{alias}</span>
          </div>

          <div className="hidden items-center gap-2 rounded-md border border-[#DFD8C6] bg-white px-2.5 py-1 font-mono text-[11px] text-[#3B493C] sm:flex">
            <span>{stats.resolution || "..."}</span>
            <span className="text-[#C7BFA9]">•</span>
            <span>{stats.fps} FPS</span>
            <span className="text-[#C7BFA9]">•</span>
            <span>{stats.kbps} KB/s</span>
            {rttMs !== null && (
              <>
                <span className="text-[#C7BFA9]">•</span>
                <span className="font-medium text-[#4E5F37]">{rttMs} ms</span>
              </>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {monitors.length > 1 && (
            <div className="flex items-center gap-1 rounded-md border border-[#D8D0BE] bg-white px-2 py-1">
              <Monitor className="h-3.5 w-3.5 text-[#607244]" />
              <select
                value={activeMonitor}
                onChange={(e) =>
                  onSendMsg({
                    type: "set_monitor",
                    index: Number(e.target.value),
                  })
                }
                className="bg-transparent text-xs outline-none"
              >
                {monitors.map((m) => (
                  <option key={m.index} value={m.index} className="bg-white">
                    Tela {m.index + 1} ({m.width}x{m.height})
                  </option>
                ))}
              </select>
            </div>
          )}

          <div className="flex items-center gap-1 rounded-md border border-[#D8D0BE] bg-white px-2 py-1">
            <Sliders className="h-3.5 w-3.5 text-[#607244]" />
            <select
              value={presetId}
              onChange={(e) => changePreset(e.target.value)}
              className="bg-transparent text-xs outline-none"
            >
              {QUALITY_PRESETS.map((p) => (
                <option key={p.id} value={p.id} className="bg-white">
                  {p.label}
                </option>
              ))}
            </select>
          </div>

          {allowInput && (
            <>
              <button
                type="button"
                onClick={() => onSendMsg({ type: "combo", keys: ["Alt", "Tab"] })}
                className="rounded-md border border-[#D8D0BE] bg-white px-2.5 py-1 hover:bg-[#EFEAE0]"
                title="Enviar Alt+Tab para o PC remoto"
              >
                Alt+Tab
              </button>
              <button
                type="button"
                onClick={() => onSendMsg({ type: "combo", keys: ["Win", "KeyD"] })}
                className="hidden rounded-md border border-[#D8D0BE] bg-white px-2.5 py-1 hover:bg-[#EFEAE0] md:inline-block"
                title="Mostrar Área de Trabalho remota (Win+D)"
              >
                Win+D
              </button>
            </>
          )}

          {allowInput && (
            <button
              type="button"
              onClick={async () => {
                await onSendLocalClipboard();
                showToast("Texto enviado.");
              }}
              className="inline-flex items-center gap-1 rounded-md border border-[#D8D0BE] bg-white px-2.5 py-1 hover:bg-[#EFEAE0]"
              title="Enviar texto da sua área de transferência para o PC remoto"
            >
              <ClipboardPaste className="h-3.5 w-3.5 text-[#607244]" />
              <span className="hidden lg:inline">Enviar texto</span>
            </button>
          )}
          <button
            type="button"
            onClick={async () => {
              await onPullRemoteClipboard();
              showToast("Texto copiado.");
            }}
            className="inline-flex items-center gap-1 rounded-md border border-[#D8D0BE] bg-white px-2.5 py-1 hover:bg-[#EFEAE0]"
            title="Copiar texto da área de transferência do PC remoto"
          >
            <ClipboardCopy className="h-3.5 w-3.5 text-[#607244]" />
            <span className="hidden lg:inline">Puxar texto</span>
          </button>

          {allowInput ? (
            <button
              type="button"
              onClick={() => setInputEnabled((v) => !v)}
              className={`inline-flex items-center gap-1 rounded-md border px-2.5 py-1 font-medium ${
                inputEnabled
                  ? "border-[#1B3224] bg-[#1B3224] text-white"
                  : "border-[#D8D0BE] bg-[#EFEAE0] text-[#5D685B]"
              }`}
              title="Ativar/Pausar envio de mouse e teclado (Atalho: Ctrl+Alt+Shift+Q)"
            >
              {inputEnabled ? (
                <MousePointer className="h-3.5 w-3.5" />
              ) : (
                <Keyboard className="h-3.5 w-3.5" />
              )}
              <span>{inputEnabled ? "Controle ativo" : "Pausado"}</span>
            </button>
          ) : (
            <span className="rounded-md border border-[#D7C49E] bg-[#F8F1E1] px-2.5 py-1 text-[#7A5B1F]">
              Somente visualização
            </span>
          )}

          <button
            type="button"
            onClick={toggleFullscreen}
            className="rounded-md border border-[#D8D0BE] bg-white p-1.5 hover:bg-[#EFEAE0]"
            title="Tela Cheia"
          >
            {isFullscreen ? (
              <Minimize2 className="h-3.5 w-3.5" />
            ) : (
              <Maximize2 className="h-3.5 w-3.5" />
            )}
          </button>

          <button
            type="button"
            onClick={handleDisconnect}
            className="inline-flex items-center gap-1.5 rounded-md bg-[#A84436] px-3 py-1 font-medium text-white hover:bg-[#92382B]"
          >
            <PhoneOff className="h-3.5 w-3.5" />
            Desconectar
          </button>
        </div>
      </header>

      {clipboardFeedback && (
        <div className="pointer-events-none fixed top-14 right-4 z-50 rounded-lg border border-[#D8D0BE] bg-white px-3.5 py-2 text-xs font-medium text-[#1B3224] shadow-md">
          {clipboardFeedback}
        </div>
      )}

      <div className="relative flex flex-1 items-center justify-center overflow-hidden bg-[#ECE6D8] p-2">
        {!hasFirstFrame && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-sm text-[#5D685B]">
            <div className="h-7 w-7 animate-spin rounded-full border-2 border-[#607244] border-t-transparent" />
            <span>Recebendo tela de {alias}...</span>
          </div>
        )}
        <canvas
          ref={canvasRef}
          onMouseMove={handleMouseMove}
          onMouseDown={handleMouseDown}
          onMouseUp={handleMouseUp}
          onWheel={handleWheel}
          onContextMenu={(e) => e.preventDefault()}
          className={`max-h-full max-w-full rounded-md object-contain shadow-sm select-none ${
            allowInput && inputEnabled ? "cursor-crosshair" : "cursor-default"
          }`}
        />
      </div>
    </div>
  );
}
