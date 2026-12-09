import { Cast, Check, ShieldCheck, X } from "lucide-react";
import type { IncomingControlRequest } from "../types";

interface ApprovalModalProps {
  request: IncomingControlRequest;
  isDark: boolean;
  onRespond: (requestId: string, accept: boolean) => Promise<void>;
}

export function ApprovalModal({
  request,
  isDark,
  onRespond,
}: ApprovalModalProps) {
  const isMirror = request.kind === "mirror";

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-[2px]">
      <div
        className={`w-full max-w-md rounded-xl border p-6 shadow-xl ${
          isDark
            ? "border-[#2D4235] bg-[#18271E] text-[#F2EDE1]"
            : "border-[#D8D0BE] bg-white text-[#17241C]"
        }`}
      >
        <div className="flex items-start gap-3.5">
          <div
            className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-lg ${
              isDark
                ? "bg-[#233524] text-[#C6D4A8]"
                : "bg-[#EEF1E4] text-[#45562E]"
            }`}
          >
            {isMirror ? (
              <Cast className="h-5 w-5" />
            ) : (
              <ShieldCheck className="h-5 w-5" />
            )}
          </div>
          <div>
            <h3 className="text-base font-semibold">
              {isMirror
                ? "Solicitação de espelhamento de tela"
                : "Solicitação de controle remoto"}
            </h3>
            <p
              className={`mt-1 text-sm ${
                isDark ? "text-[#BAC5B8]" : "text-[#525D50]"
              }`}
            >
              {isMirror ? (
                <>
                  O computador <strong>{request.alias}</strong> (
                  <span className="font-mono text-xs">{request.remote_ip}</span>
                  ) quer espelhar a tela dele neste computador (somente
                  visualização).
                </>
              ) : (
                <>
                  O computador <strong>{request.alias}</strong> (
                  <span className="font-mono text-xs">{request.remote_ip}</span>
                  ) está pedindo acesso para visualizar e controlar este PC.
                </>
              )}
            </p>
          </div>
        </div>

        <div className="mt-6 flex justify-end gap-2.5">
          <button
            onClick={() => onRespond(request.request_id, false)}
            className={`inline-flex items-center gap-1.5 rounded-lg border px-4 py-2 text-sm font-medium ${
              isDark
                ? "border-[#2E4436] bg-[#132018] text-[#D8D3C5] hover:bg-[#1E3024]"
                : "border-[#D8D0BE] bg-[#FAF7F0] text-[#4C5649] hover:bg-[#EFEAE0]"
            }`}
          >
            <X className="h-4 w-4 text-[#A84436]" />
            Recusar
          </button>
          <button
            onClick={() => onRespond(request.request_id, true)}
            className={`inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-sm font-medium ${
              isDark
                ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                : "bg-[#1B3224] text-white hover:bg-[#254330]"
            }`}
          >
            <Check className="h-4 w-4" />
            Aceitar
          </button>
        </div>
      </div>
    </div>
  );
}
