import { useState } from "react";
import { Download, Moon, RefreshCw, Sun } from "lucide-react";
import type { AppConfig, UpdateInfo, UpdateProgress } from "../types";

interface SettingsViewProps {
  config: AppConfig;
  appVersion: string;
  isDark: boolean;
  updateInfo: UpdateInfo | null;
  updateProgress: UpdateProgress | null;
  checkingUpdate: boolean;
  installingUpdate: boolean;
  updateError: string | null;
  onUpdateConfig: (partial: Partial<AppConfig>) => Promise<void>;
  onCheckUpdate: () => Promise<void>;
  onInstallUpdate: (assetUrl: string) => Promise<void>;
}

export function SettingsView({
  config,
  appVersion,
  isDark,
  updateInfo,
  updateProgress,
  checkingUpdate,
  installingUpdate,
  updateError,
  onUpdateConfig,
  onCheckUpdate,
  onInstallUpdate,
}: SettingsViewProps) {
  const [customRepo, setCustomRepo] = useState("");

  const surface = isDark
    ? "bg-[#18271E] border-[#293D31]"
    : "bg-white border-[#E0D9C8]";
  const subText = isDark ? "text-[#A3B0A1]" : "text-[#5D685B]";
  const inputBg = isDark
    ? "bg-[#111D16] border-[#2C4134] text-[#F2EDE1]"
    : "bg-[#FAF7F0] border-[#D8D0BE] text-[#17241C]";
  const divider = isDark ? "border-[#26382C]" : "border-[#ECE6D8]";

  const formatMb = (bytes?: number | null) => {
    if (!bytes) return "";
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  };

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-2xl font-semibold tracking-tight">Configurações</h2>
        <p className={`mt-1 text-sm ${subText}`}>
          Aparência da interface, qualidade da transmissão, rede e atualizações.
        </p>
      </div>

      {/* App Self-Updater Card */}
      <div className={`rounded-xl border p-6 ${surface}`}>
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div>
            <div className="flex items-center gap-2.5">
              <h3 className="text-base font-semibold">
                Atualizações do aplicativo
              </h3>
              <span
                className={`rounded px-2 py-0.5 font-mono text-xs ${
                  isDark
                    ? "bg-[#213227] text-[#C8D1B8]"
                    : "bg-[#EFEAE0] text-[#4C5649]"
                }`}
              >
                v{appVersion}
              </span>
            </div>
            <p className={`mt-1 text-xs ${subText}`}>
              Baixe e instale novas versões publicadas no GitHub em 1 clique, sem
              precisar redistribuir o executável manualmente.
            </p>
          </div>

          <button
            type="button"
            disabled={checkingUpdate || installingUpdate}
            onClick={() => void onCheckUpdate()}
            className={`inline-flex items-center gap-2 rounded-lg border px-3.5 py-2 text-sm font-medium transition disabled:opacity-50 ${
              isDark
                ? "border-[#2E4436] bg-[#1F3226] text-[#F2EDE1] hover:bg-[#273E2F]"
                : "border-[#D6CEBC] bg-[#FAF7F0] text-[#1B3224] hover:bg-[#EFEAE0]"
            }`}
          >
            <RefreshCw
              className={`h-4 w-4 text-[#607244] ${
                checkingUpdate ? "animate-spin" : ""
              }`}
            />
            {checkingUpdate ? "Verificando..." : "Verificar atualizações"}
          </button>
        </div>

        {updateError && (
          <div
            className={`mt-4 rounded-lg border px-3.5 py-2.5 text-sm ${
              isDark
                ? "border-[#683731] bg-[#311C1A] text-[#E6A39B]"
                : "border-[#E3C1BC] bg-[#FBF2F0] text-[#963B2F]"
            }`}
          >
            {updateError}
          </div>
        )}

        {updateInfo && (
          <div
            className={`mt-4 rounded-lg border p-4 ${
              updateInfo.has_update
                ? isDark
                  ? "border-[#455B3B] bg-[#1E2E20]"
                  : "border-[#BAC6A6] bg-[#F3F5EC]"
                : isDark
                  ? "border-[#2B4033] bg-[#121E17]"
                  : "border-[#E3DCCB] bg-[#FAF7F0]"
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <p className="text-sm font-semibold">
                  {updateInfo.has_update
                    ? `Nova versão disponível: v${updateInfo.latest_version}`
                    : updateInfo.release_name === "Nenhuma release publicada ainda"
                      ? updateInfo.release_name
                      : `Você já está na versão mais recente (v${updateInfo.current_version})`}
                </p>
                {updateInfo.notes && (
                  <p className={`mt-1 whitespace-pre-line text-xs ${subText}`}>
                    {updateInfo.notes}
                  </p>
                )}
              </div>

              {updateInfo.has_update && updateInfo.asset_url && (
                <button
                  type="button"
                  disabled={installingUpdate}
                  onClick={() => void onInstallUpdate(updateInfo.asset_url!)}
                  className={`inline-flex items-center gap-2 rounded-lg px-4 py-2 text-sm font-medium transition disabled:opacity-60 ${
                    isDark
                      ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                      : "bg-[#1B3224] text-white hover:bg-[#254330]"
                  }`}
                >
                  <Download className="h-4 w-4" />
                  {installingUpdate
                    ? `Atualizando (${updateProgress?.percent ?? 0}%)...`
                    : `Atualizar agora ${
                        updateInfo.asset_size
                          ? `(${formatMb(updateInfo.asset_size)})`
                          : ""
                      }`}
                </button>
              )}
            </div>

            {installingUpdate && updateProgress && (
              <div className="mt-3">
                <div className="h-2 w-full overflow-hidden rounded-full bg-[#DFD8C6]">
                  <div
                    className="h-full bg-[#607244] transition-all"
                    style={{ width: `${updateProgress.percent}%` }}
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {customRepo !== "__hidden__" && (
          <p className={`mt-3 text-[11px] ${subText}`}>
            Fonte de atualizações:{" "}
            <span className="font-mono">github.com/IcaroGundim/localcontrol</span>
          </p>
        )}
        {false && setCustomRepo}
      </div>

      {/* Appearance & Streaming Settings */}
      <div className={`rounded-xl border p-6 ${surface}`}>
        <div className="space-y-6">
          <div
            className={`flex flex-wrap items-center justify-between gap-4 border-b pb-5 ${divider}`}
          >
            <div>
              <p className="font-medium">Tema visual</p>
              <p className={`text-xs ${subText}`}>
                Claro (branco e bege com verde escuro) ou Escuro (verde musgo e
                oliva).
              </p>
            </div>
            <div className="flex gap-2">
              <button
                onClick={() => onUpdateConfig({ theme: "light" })}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-3.5 py-2 text-sm font-medium transition ${
                  config.theme === "light"
                    ? "border-[#1B3224] bg-[#1B3224] text-white"
                    : "border-[#2E4436] text-[#A3B0A1] hover:bg-[#1E3024]"
                }`}
              >
                <Sun className="h-4 w-4" />
                Claro
              </button>
              <button
                onClick={() => onUpdateConfig({ theme: "dark" })}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-3.5 py-2 text-sm font-medium transition ${
                  config.theme === "dark"
                    ? "border-[#607244] bg-[#607244] text-[#FAF7F0]"
                    : "border-[#D6CEBC] bg-[#FAF7F0] text-[#4C5649] hover:bg-[#EFEAE0]"
                }`}
              >
                <Moon className="h-4 w-4" />
                Escuro
              </button>
            </div>
          </div>

          <div
            className={`grid grid-cols-1 gap-5 border-b pb-5 sm:grid-cols-3 ${divider}`}
          >
            <div>
              <label className={`mb-2 block text-xs font-medium ${subText}`}>
                Qualidade de imagem ({config.quality}%)
              </label>
              <input
                type="range"
                min={30}
                max={95}
                value={config.quality}
                onChange={(e) =>
                  onUpdateConfig({ quality: Number(e.target.value) })
                }
                className="w-full accent-[#607244]"
              />
            </div>

            <div>
              <label className={`mb-2 block text-xs font-medium ${subText}`}>
                Resolução máxima
              </label>
              <select
                value={config.max_width}
                onChange={(e) =>
                  onUpdateConfig({ max_width: Number(e.target.value) })
                }
                className={`w-full rounded-lg border px-3 py-2 text-sm outline-none focus:border-[#607244] ${inputBg}`}
              >
                <option value={1280}>HD (1280px)</option>
                <option value={1600}>HD+ (1600px)</option>
                <option value={1920}>Full HD (1920px)</option>
                <option value={0}>Nativa (sem reduzir)</option>
              </select>
            </div>

            <div>
              <label className={`mb-2 block text-xs font-medium ${subText}`}>
                Taxa de quadros ({config.max_fps} FPS)
              </label>
              <input
                type="range"
                min={10}
                max={45}
                value={config.max_fps}
                onChange={(e) =>
                  onUpdateConfig({ max_fps: Number(e.target.value) })
                }
                className="w-full accent-[#607244]"
              />
            </div>
          </div>

          <div className="grid grid-cols-1 gap-4 text-sm sm:grid-cols-2">
            <div
              className={`rounded-lg border p-3.5 ${
                isDark
                  ? "border-[#2B4033] bg-[#121E17]"
                  : "border-[#E3DCCB] bg-[#FAF7F0]"
              }`}
            >
              <span className={`block text-xs ${subText}`}>
                Porta de controle (TCP / WebSocket)
              </span>
              <span className="mt-0.5 block font-mono font-semibold">
                {config.port}
              </span>
            </div>
            <div
              className={`rounded-lg border p-3.5 ${
                isDark
                  ? "border-[#2B4033] bg-[#121E17]"
                  : "border-[#E3DCCB] bg-[#FAF7F0]"
              }`}
            >
              <span className={`block text-xs ${subText}`}>
                Porta de descoberta LAN (UDP)
              </span>
              <span className="mt-0.5 block font-mono font-semibold">
                {config.discovery_port}
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
