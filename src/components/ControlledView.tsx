import { useState } from "react";
import {
  Check,
  Copy,
  Eye,
  KeyRound,
  MousePointerClick,
  PowerOff,
  Radio,
  RefreshCw,
  Shield,
  ShieldAlert,
} from "lucide-react";
import type { ActiveHostSession, AppConfig } from "../types";

interface ControlledViewProps {
  config: AppConfig;
  localIps: string[];
  activeHostSession: ActiveHostSession | null;
  isDark: boolean;
  onUpdateConfig: (partial: Partial<AppConfig>) => Promise<void>;
  onRegeneratePin: () => Promise<void>;
  onTerminateSession: () => Promise<void>;
}

export function ControlledView({
  config,
  localIps,
  activeHostSession,
  isDark,
  onUpdateConfig,
  onRegeneratePin,
  onTerminateSession,
}: ControlledViewProps) {
  const [aliasDraft, setAliasDraft] = useState(config.alias);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const surface = isDark
    ? "bg-[#18271E] border-[#293D31]"
    : "bg-white border-[#E0D9C8]";
  const subText = isDark ? "text-[#A3B0A1]" : "text-[#5D685B]";
  const inputBg = isDark
    ? "bg-[#111D16] border-[#2C4134] text-[#F2EDE1]"
    : "bg-[#FAF7F0] border-[#D8D0BE] text-[#17241C]";
  const divider = isDark ? "border-[#26382C]" : "border-[#ECE6D8]";

  const copyText = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      setTimeout(() => setCopiedKey(null), 1500);
    } catch {
      // ignore
    }
  };

  const saveAlias = async (e: React.FormEvent) => {
    e.preventDefault();
    if (aliasDraft.trim() && aliasDraft.trim() !== config.alias) {
      await onUpdateConfig({ alias: aliasDraft.trim() });
    }
  };

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-2xl font-semibold tracking-tight">
          Receber controle neste computador
        </h2>
        <p className={`mt-1 text-sm ${subText}`}>
          Defina como outro computador seu pode se conectar a esta máquina.
        </p>
      </div>

      {/* Active Session Banner */}
      {activeHostSession && (
        <div
          className={`flex flex-wrap items-center justify-between gap-4 rounded-xl border p-4 ${
            isDark
              ? "border-[#5D4C2D] bg-[#262116]"
              : "border-[#D7C49E] bg-[#F8F1E1]"
          }`}
        >
          <div className="flex items-center gap-3">
            <div
              className={`flex h-10 w-10 items-center justify-center rounded-lg ${
                isDark
                  ? "bg-[#3A301D] text-[#E6C989]"
                  : "bg-[#EFE3C8] text-[#7A5B1F]"
              }`}
            >
              <ShieldAlert className="h-5 w-5" />
            </div>
            <div>
              <h3 className="text-sm font-semibold">
                Sessão remota ativa neste computador
              </h3>
              <p className={`text-xs ${subText}`}>
                Controlado por <strong>{activeHostSession.controller_alias}</strong>{" "}
                ({activeHostSession.controller_ip}) •{" "}
                {activeHostSession.allow_input
                  ? "Mouse e teclado habilitados"
                  : "Somente visualização"}
              </p>
            </div>
          </div>

          <button
            onClick={onTerminateSession}
            className="inline-flex items-center gap-2 rounded-lg bg-[#A84436] px-4 py-2 text-sm font-medium text-white transition hover:bg-[#92382B]"
          >
            <PowerOff className="h-4 w-4" />
            Encerrar sessão
          </button>
        </div>
      )}

      {/* Identity & Availability Card */}
      <div className={`rounded-xl border p-6 ${surface}`}>
        <div className="flex flex-col items-start justify-between gap-6 sm:flex-row sm:items-center">
          <div className="flex items-center gap-4">
            <div
              className={`flex h-14 w-14 items-center justify-center rounded-xl border ${
                config.accepting_control
                  ? isDark
                    ? "border-[#465936] bg-[#233423] text-[#C2D49D]"
                    : "border-[#C7D0B6] bg-[#EEF1E4] text-[#45562E]"
                  : isDark
                    ? "border-[#2A3B30] bg-[#132018] text-[#849082]"
                    : "border-[#E0D9C8] bg-[#F5F1E8] text-[#788075]"
              }`}
            >
              <Radio className="h-6 w-6" />
            </div>
            <div>
              <h3 className="text-lg font-semibold">{config.alias}</h3>
              <p className={`text-sm ${subText}`}>
                {config.accepting_control
                  ? "Visível na rede e pronto para conexões"
                  : "Recebimento de controle pausado"}
              </p>

              <div className="mt-2.5 flex flex-wrap items-center gap-2">
                {localIps.length === 0 ? (
                  <span className={`text-xs ${subText}`}>
                    Nenhum IP local detectado
                  </span>
                ) : (
                  localIps.map((ip) => (
                    <button
                      key={ip}
                      onClick={() => copyText(ip, ip)}
                      title="Copiar IP"
                      className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 font-mono text-xs transition ${
                        isDark
                          ? "border-[#2B4033] bg-[#121E17] text-[#D8D3C5] hover:border-[#607244]"
                          : "border-[#DED7C6] bg-[#FAF7F0] text-[#1B3224] hover:border-[#607244]"
                      }`}
                    >
                      <span>
                        {ip}:{config.port}
                      </span>
                      {copiedKey === ip ? (
                        <Check className="h-3.5 w-3.5 text-[#607244]" />
                      ) : (
                        <Copy className="h-3 w-3 opacity-60" />
                      )}
                    </button>
                  ))
                )}
              </div>
            </div>
          </div>

          <button
            onClick={() =>
              onUpdateConfig({
                accepting_control: !config.accepting_control,
              })
            }
            className={`shrink-0 rounded-lg px-4 py-2.5 text-sm font-medium transition ${
              config.accepting_control
                ? isDark
                  ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                  : "bg-[#1B3224] text-white hover:bg-[#254330]"
                : isDark
                  ? "border border-[#2E4436] bg-[#132018] text-[#D8D3C5] hover:bg-[#1F3125]"
                  : "border border-[#D5CDBB] bg-[#F5F1E8] text-[#1B3224] hover:bg-[#EAE3D2]"
            }`}
          >
            {config.accepting_control
              ? "Aceitando conexões"
              : "Ativar recebimento"}
          </button>
        </div>
      </div>

      {/* Security & Permissions */}
      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        {/* Access Mode */}
        <div className={`rounded-xl border p-5 ${surface}`}>
          <div className="mb-4 flex items-center gap-2">
            <Shield className="h-4 w-4 text-[#607244]" />
            <h3 className="font-semibold">Autorização de acesso</h3>
          </div>

          <div className="space-y-2.5">
            <button
              type="button"
              onClick={() => onUpdateConfig({ auth_mode: "manual" })}
              className={`w-full rounded-lg border p-3.5 text-left transition ${
                config.auth_mode === "manual"
                  ? isDark
                    ? "border-[#607244] bg-[#213123]"
                    : "border-[#607244] bg-[#F2F4EC]"
                  : isDark
                    ? "border-[#273B2E] hover:border-[#3A5342]"
                    : "border-[#E3DCCB] hover:border-[#C7BFA9]"
              }`}
            >
              <div className="flex items-center justify-between">
                <span className="text-sm font-medium">Aprovação manual</span>
                {config.auth_mode === "manual" && (
                  <span
                    className={`rounded px-2 py-0.5 text-[11px] font-medium ${
                      isDark
                        ? "bg-[#607244] text-[#FAF7F0]"
                        : "bg-[#1B3224] text-white"
                    }`}
                  >
                    Selecionado
                  </span>
                )}
              </div>
              <p className={`mt-1 text-xs ${subText}`}>
                Solicita confirmação na tela antes de iniciar qualquer controle.
              </p>
            </button>

            <button
              type="button"
              onClick={() => onUpdateConfig({ auth_mode: "pin" })}
              className={`w-full rounded-lg border p-3.5 text-left transition ${
                config.auth_mode === "pin"
                  ? isDark
                    ? "border-[#607244] bg-[#213123]"
                    : "border-[#607244] bg-[#F2F4EC]"
                  : isDark
                    ? "border-[#273B2E] hover:border-[#3A5342]"
                    : "border-[#E3DCCB] hover:border-[#C7BFA9]"
              }`}
            >
              <div className="flex items-center justify-between">
                <span className="text-sm font-medium">
                  Acesso direto com PIN
                </span>
                {config.auth_mode === "pin" && (
                  <span
                    className={`rounded px-2 py-0.5 text-[11px] font-medium ${
                      isDark
                        ? "bg-[#607244] text-[#FAF7F0]"
                        : "bg-[#1B3224] text-white"
                    }`}
                  >
                    Selecionado
                  </span>
                )}
              </div>
              <p className={`mt-1 text-xs ${subText}`}>
                Permite conectar ao seu próprio PC informando o código de 6
                dígitos.
              </p>
            </button>
          </div>

          {config.auth_mode === "pin" && (
            <div
              className={`mt-4 flex items-center justify-between rounded-lg border p-3.5 ${
                isDark
                  ? "border-[#2B4033] bg-[#121E17]"
                  : "border-[#DFD8C7] bg-[#FAF7F0]"
              }`}
            >
              <div className="flex items-center gap-2.5">
                <KeyRound className="h-4 w-4 text-[#607244]" />
                <div>
                  <span className={`block text-[11px] uppercase ${subText}`}>
                    PIN atual
                  </span>
                  <span className="font-mono text-xl font-bold tracking-widest">
                    {config.pin}
                  </span>
                </div>
              </div>
              <div className="flex items-center gap-2">
                <button
                  onClick={() => copyText("pin", config.pin)}
                  className={`rounded-md border px-2.5 py-1.5 text-xs font-medium ${
                    isDark
                      ? "border-[#2E4436] hover:bg-[#1E3024]"
                      : "border-[#D6CEBC] bg-white hover:bg-[#F5F1E8]"
                  }`}
                >
                  {copiedKey === "pin" ? "Copiado" : "Copiar"}
                </button>
                <button
                  onClick={onRegeneratePin}
                  title="Gerar novo PIN"
                  className={`rounded-md border p-1.5 ${
                    isDark
                      ? "border-[#2E4436] hover:bg-[#1E3024]"
                      : "border-[#D6CEBC] bg-white hover:bg-[#F5F1E8]"
                  }`}
                >
                  <RefreshCw className="h-4 w-4" />
                </button>
              </div>
            </div>
          )}
        </div>

        {/* Device Name & Input Permissions */}
        <div className={`flex flex-col justify-between rounded-xl border p-5 ${surface}`}>
          <div>
            <div className="mb-4 flex items-center gap-2">
              <MousePointerClick className="h-4 w-4 text-[#607244]" />
              <h3 className="font-semibold">Identificação e permissões</h3>
            </div>

            <form onSubmit={saveAlias} className="space-y-2">
              <label className={`block text-xs font-medium ${subText}`}>
                Nome deste computador na rede
              </label>
              <div className="flex gap-2">
                <input
                  type="text"
                  value={aliasDraft}
                  onChange={(e) => setAliasDraft(e.target.value)}
                  className={`flex-1 rounded-lg border px-3 py-2 text-sm outline-none focus:border-[#607244] ${inputBg}`}
                />
                <button
                  type="submit"
                  className={`rounded-lg px-4 py-2 text-sm font-medium ${
                    isDark
                      ? "bg-[#607244] text-[#FAF7F0] hover:bg-[#6E824F]"
                      : "bg-[#1B3224] text-white hover:bg-[#254330]"
                  }`}
                >
                  Salvar
                </button>
              </div>
            </form>

            <div
              className={`mt-5 flex items-center justify-between border-t pt-4 ${divider}`}
            >
              <div className="flex items-center gap-3 pr-3">
                <Eye className="h-4 w-4 shrink-0 text-[#607244]" />
                <div>
                  <p className="text-sm font-medium">
                    Permitir mouse e teclado
                  </p>
                  <p className={`text-xs ${subText}`}>
                    Desative para liberar apenas visualização da tela.
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={() =>
                  onUpdateConfig({ allow_input: !config.allow_input })
                }
                className={`relative h-6 w-11 shrink-0 rounded-full transition ${
                  config.allow_input
                    ? "bg-[#607244]"
                    : isDark
                      ? "bg-[#2C3B31]"
                      : "bg-[#CFC7B5]"
                }`}
              >
                <span
                  className={`absolute top-0.5 left-0.5 h-5 w-5 rounded-full bg-white transition-transform ${
                    config.allow_input ? "translate-x-5" : "translate-x-0"
                  }`}
                />
              </button>
            </div>
          </div>

          <p className={`mt-4 border-t pt-3 text-xs ${divider} ${subText}`}>
            Deixe o aplicativo aberto (ou minimizado) para que outros
            dispositivos da sua rede possam encontrá-lo.
          </p>
        </div>
      </div>
    </div>
  );
}
