import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Cast, Maximize2, Minimize2, PhoneOff } from "lucide-react";
import type { ParsedVideoFrame } from "../types";

interface MirrorViewerViewProps {
  presenterAlias: string;
  presenterIp: string;
  subscribeFrames: (cb: (frame: ParsedVideoFrame) => void) => () => void;
  onCloseMirror: () => Promise<void>;
}

export function MirrorViewerView({
  presenterAlias,
  presenterIp,
  subscribeFrames,
  onCloseMirror,
}: MirrorViewerViewProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [hasFirstFrame, setHasFirstFrame] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);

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
        <div className="flex items-center gap-2.5">
          <div className="flex h-7 w-7 items-center justify-center rounded-md bg-[#EEF1E4] text-[#4E5F37]">
            <Cast className="h-4 w-4" />
          </div>
          <div>
            <span className="text-sm font-semibold">
              Espelhamento de {presenterAlias}
            </span>
            <span className="ml-2 rounded bg-[#EFEAE0] px-2 py-0.5 font-mono text-[11px] text-[#5D685B]">
              {presenterIp} • Somente visualização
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

      <div className="relative flex flex-1 items-center justify-center overflow-hidden bg-[#ECE6D8] p-2">
        {!hasFirstFrame && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 text-sm text-[#5D685B]">
            <div className="h-7 w-7 animate-spin rounded-full border-2 border-[#607244] border-t-transparent" />
            <span>Aguardando imagem de {presenterAlias}...</span>
          </div>
        )}
        <canvas
          ref={canvasRef}
          className="max-h-full max-w-full rounded-md object-contain shadow-sm select-none"
        />
      </div>
    </div>
  );
}
