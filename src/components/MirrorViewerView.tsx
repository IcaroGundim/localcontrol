import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Cast, Maximize2, Minimize2, PhoneOff } from "lucide-react";
import type { ParsedCursorPacket, ParsedVideoFrame } from "../types";

interface MirrorViewerViewProps {
  presenterAlias: string;
  presenterIp: string;
  subscribeFrames: (cb: (frame: ParsedVideoFrame) => void) => () => void;
  subscribeCursor: (cb: (cursor: ParsedCursorPacket) => void) => () => void;
  onCloseMirror: () => Promise<void>;
}

export function MirrorViewerView({
  presenterAlias,
  presenterIp,
  subscribeFrames,
  subscribeCursor,
  onCloseMirror,
}: MirrorViewerViewProps) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const cursorRef = useRef<HTMLDivElement | null>(null);
  const clickRingRef = useRef<HTMLDivElement | null>(null);
  const lastCursorRef = useRef<ParsedCursorPacket | null>(null);

  const [hasFirstFrame, setHasFirstFrame] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [mirrorStats, setMirrorStats] = useState({
    fps: 0,
    kbps: 0,
    resolution: "",
  });

  const positionCursor = (cur: ParsedCursorPacket) => {
    const cursorEl = cursorRef.current;
    const canvas = canvasRef.current;
    const stage = stageRef.current;
    if (!cursorEl || !canvas || !stage) return;

    if (!cur.visible) {
      cursorEl.style.opacity = "0";
      return;
    }

    const cRect = canvas.getBoundingClientRect();
    const sRect = stage.getBoundingClientRect();
    if (cRect.width <= 0 || cRect.height <= 0) return;

    const x = cRect.left - sRect.left + cur.x_norm * cRect.width;
    const y = cRect.top - sRect.top + cur.y_norm * cRect.height;
    cursorEl.style.opacity = "1";
    cursorEl.style.transform = `translate3d(${x.toFixed(1)}px, ${y.toFixed(1)}px, 0)`;

    if (clickRingRef.current) {
      clickRingRef.current.style.opacity = cur.clicking ? "1" : "0";
      clickRingRef.current.style.transform = cur.clicking
        ? "scale(1)"
        : "scale(0.5)";
    }
  };

  useEffect(() => {
    let disposed = false;
    let decoding = false;
    let pending: ParsedVideoFrame | null = null;
    let firstSeen = false;
    let framesInSec = 0;
    let bytesInSec = 0;
    let latestRes = "";

    const statsTimer = setInterval(() => {
      setMirrorStats({
        fps: framesInSec,
        kbps: Math.round(bytesInSec / 1024),
        resolution: latestRes,
      });
      framesInSec = 0;
      bytesInSec = 0;
    }, 1000);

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
            if (lastCursorRef.current) {
              positionCursor(lastCursorRef.current);
            }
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

    const unsubFrame = subscribeFrames((frame) => {
      framesInSec += 1;
      bytesInSec += frame.jpeg.byteLength;
      latestRes = `${frame.width}x${frame.height}`;
      pending = frame;
      pump();
    });

    const unsubCursor = subscribeCursor((cur) => {
      lastCursorRef.current = cur;
      positionCursor(cur);
    });

    const onResize = () => {
      if (lastCursorRef.current) {
        positionCursor(lastCursorRef.current);
      }
    };
    window.addEventListener("resize", onResize);

    return () => {
      disposed = true;
      clearInterval(statsTimer);
      unsubFrame();
      unsubCursor();
      window.removeEventListener("resize", onResize);
    };
  }, [subscribeFrames, subscribeCursor]);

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

  const handleClose = async () => {
    if (isFullscreen) {
      try {
        await getCurrentWindow().setFullscreen(false);
      } catch {
        // ignore
      }
    }
    await onCloseMirror();
  };

  return (
    <div className="fixed inset-0 z-40 flex flex-col bg-[#F5F1E8] text-[#17241C]">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-[#DFD8C6] bg-[#FAF8F3] px-4 py-2.5 text-xs">
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-md bg-[#EEF1E4] text-[#4E5F37]">
            <Cast className="h-4 w-4" />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-sm font-semibold">
              Espelhamento de {presenterAlias}
            </span>
            <span className="rounded bg-[#EFEAE0] px-2 py-0.5 font-mono text-[11px] text-[#5D685B]">
              {presenterIp} • Somente visualização
            </span>
            <span className="hidden rounded border border-[#DFD8C6] bg-white px-2 py-0.5 font-mono text-[11px] text-[#3B493C] sm:inline-block">
              {mirrorStats.resolution || "..."} • {mirrorStats.fps} FPS •{" "}
              {mirrorStats.kbps} KB/s
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={toggleFullscreen}
            className="rounded-md border border-[#D8D0BE] bg-white p-1.5 hover:bg-[#EFEAE0]"
            title="Tela Cheia"
          >
            {isFullscreen ? (
              <Minimize2 className="h-4 w-4" />
            ) : (
              <Maximize2 className="h-4 w-4" />
            )}
          </button>

          <button
            type="button"
            onClick={handleClose}
            className="inline-flex items-center gap-1.5 rounded-md bg-[#A84436] px-3 py-1.5 font-medium text-white hover:bg-[#92382B]"
          >
            <PhoneOff className="h-3.5 w-3.5" />
            Fechar espelhamento
          </button>
        </div>
      </header>

      <div
        ref={stageRef}
        className="relative flex flex-1 items-center justify-center overflow-hidden bg-[#ECE6D8] p-2"
      >
        {!hasFirstFrame && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-sm text-[#5D685B]">
            <div className="h-7 w-7 animate-spin rounded-full border-2 border-[#607244] border-t-transparent" />
            <span>Aguardando imagem de {presenterAlias}...</span>
          </div>
        )}

        <canvas
          ref={canvasRef}
          className="max-h-full max-w-full rounded-md shadow-sm select-none"
        />

        {/* 60Hz GPU-composited Presenter Cursor Overlay */}
        <div
          ref={cursorRef}
          style={{ opacity: 0, left: 0, top: 0 }}
          className="pointer-events-none absolute z-10 will-change-transform"
        >
          <div
            ref={clickRingRef}
            style={{ opacity: 0 }}
            className="absolute -top-3 -left-3 h-7 w-7 rounded-full border-2 border-[#607244] bg-[#607244]/20 transition-all duration-100"
          />
          <svg
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill="none"
            xmlns="http://www.w3.org/2000/svg"
            className="drop-shadow-[0_1px_2px_rgba(0,0,0,0.45)]"
          >
            <path
              d="M4 2L20 11.5L12.5 13.5L9.5 21L4 2Z"
              fill="#FFFFFF"
              stroke="#17241C"
              strokeWidth="1.75"
              strokeLinejoin="round"
            />
          </svg>
        </div>
      </div>
    </div>
  );
}
