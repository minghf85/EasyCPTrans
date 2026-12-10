import { useState } from "react";
import { Loader2, MonitorSmartphone, ShieldCheck } from "lucide-react";
import { api } from "../lib/api";
import { tr, type Locale } from "../lib/i18n";
import { Switch } from "./Switch";
import { WinVRestartPrompt } from "./WinVRestartPrompt";
import { buttonPrimary, buttonSecondary, overlay, modalPanel } from "./ui";

interface Props {
  locale: Locale;
  /** `winVApplied` tells the caller the launcher shortcut actually changed. */
  onComplete: (result: { winVApplied: boolean }) => void;
}

const DEFAULT_SHORTCUT = "CommandOrControl+Shift+V";
const WIN_V_SHORTCUT = "Super+V";

/**
 * First-run setup. Two choices, both reversible from Settings:
 *
 * 1. Turn the Windows clipboard-history panel off, so it stops competing for
 *    Win+V and this app becomes the single history.
 * 2. Claim Win+V as the launcher. Explorer only releases the shortcut after a
 *    reboot reads Explorer\Advanced\DisabledHotkeys, so that value is written
 *    immediately and the user picks restart now or later; until the reboot the
 *    keyboard hook keeps Win+V working.
 */
export function OnboardingModal({ locale, onComplete }: Props) {
  const [disableWinHistory, setDisableWinHistory] = useState(true);
  const [useWinV, setUseWinV] = useState(true);
  const [busy, setBusy] = useState(false);
  const [winVFailed, setWinVFailed] = useState(false);
  const [restartPrompt, setRestartPrompt] = useState(false);
  const [error, setError] = useState("");

  const finish = async () => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (disableWinHistory) {
        await api.setWindowsClipboardHistory(false).catch((err) => setError(String(err)));
      }
      if (useWinV && !winVFailed) {
        try {
          await api.setConfig({ shortcut: WIN_V_SHORTCUT });
          const report = await api.refreshGlobalShortcuts();
          if (report.failed.length > 0) throw new Error("registration refused");
        } catch {
          await api.setConfig({ shortcut: DEFAULT_SHORTCUT }).catch(() => {});
          await api.refreshGlobalShortcuts().catch(() => {});
          setWinVFailed(true);
          return;
        }
        // The shell owns Win+V until a reboot reads DisabledHotkeys, so write
        // that value now and let the user pick when to restart.
        const status = await api.superVStatus().catch(() => null);
        if (status && !status.available) {
          try {
            await api.disableSuperVHotkey();
          } catch (err) {
            setError(String(err));
            return;
          }
          setRestartPrompt(true);
          return;
        }
      }
      onComplete({ winVApplied: useWinV && !winVFailed });
    } finally {
      setBusy(false);
    }
  };

  if (restartPrompt) {
    return (
      <WinVRestartPrompt
        locale={locale}
        onClose={() => onComplete({ winVApplied: true })}
        onBeforeRestart={() => onComplete({ winVApplied: true })}
      />
    );
  }

  return (
    <div className={overlay}>
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="onboarding-title"
        className={`eacp-animate-pop w-full max-w-lg overflow-hidden ${modalPanel}`}
      >
        <div className="flex items-start gap-3 border-b border-gray-200 p-5">
          <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-brand text-white">
            <MonitorSmartphone className="h-5 w-5" aria-hidden />
          </span>
          <div className="min-w-0">
            <h2 id="onboarding-title" className="text-base font-semibold tracking-tight text-gray-900">
              {tr(locale, "onboardingTitle")}
            </h2>
            <p className="mt-1 text-sm leading-5 text-gray-500">{tr(locale, "onboardingDesc")}</p>
          </div>
        </div>

        <div className="space-y-3 p-5">
          <div className="flex items-start justify-between gap-4 rounded-xl border border-gray-200 px-4 py-3.5">
            <div className="min-w-0">
              <p className="flex items-center gap-2 text-sm font-medium text-gray-900">
                <ShieldCheck className="h-4 w-4 shrink-0 text-blue-600" aria-hidden />
                {tr(locale, "onboardingWinHistoryLabel")}
              </p>
              <p className="mt-1 text-xs leading-5 text-gray-500">
                {tr(locale, "onboardingWinHistoryDesc")}
              </p>
            </div>
            <Switch checked={disableWinHistory} onChange={setDisableWinHistory} label={tr(locale, "onboardingWinHistoryLabel")} />
          </div>

          <div className="flex items-start justify-between gap-4 rounded-xl border border-gray-200 px-4 py-3.5">
            <div className="min-w-0">
              <p className="flex items-center gap-2 text-sm font-medium text-gray-900">
                <span className="inline-flex h-4 shrink-0 items-center rounded border border-gray-300 bg-gray-50 px-1 font-mono text-[10px] text-gray-600">
                  Win+V
                </span>
                {tr(locale, "onboardingWinVLabel")}
              </p>
              <p className="mt-1 text-xs leading-5 text-gray-500">{tr(locale, "onboardingWinVDesc")}</p>
            </div>
            <Switch checked={useWinV} onChange={setUseWinV} label={tr(locale, "onboardingWinVLabel")} />
          </div>

          {winVFailed && (
            <p role="status" className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs leading-5 text-amber-700">
              {tr(locale, "onboardingWinVFailed")}
            </p>
          )}
          {error && (
            <p role="alert" className="rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-xs leading-5 text-red-700">
              {error}
            </p>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-gray-200 bg-gray-50/60 px-5 py-3.5">
          <button
            type="button"
            className={buttonSecondary}
            disabled={busy}
            onClick={() => onComplete({ winVApplied: false })}
          >
            {tr(locale, "onboardingSkip")}
          </button>
          <button type="button" className={buttonPrimary} disabled={busy} onClick={() => void finish()}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr(locale, "onboardingFinish")}
          </button>
        </div>
      </div>
    </div>
  );
}
