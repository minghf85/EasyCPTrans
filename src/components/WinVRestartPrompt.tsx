import { useState } from "react";
import { Loader2, Power } from "lucide-react";
import { api } from "../lib/api";
import { tr, type Locale } from "../lib/i18n";
import { buttonPrimary, buttonSecondary, overlay, modalPanel } from "./ui";

interface Props {
  locale: Locale;
  /** "Restart later": dismiss and keep the current session. */
  onClose: () => void;
  /** Runs before the restart request, so callers can persist state first. */
  onBeforeRestart?: () => void;
}

/**
 * Shown after the app claims Win+V: Explorer only releases the shortcut after
 * a reboot reads Explorer\Advanced\DisabledHotkeys, so the user picks when.
 */
export function WinVRestartPrompt({ locale, onClose, onBeforeRestart }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const restartNow = async () => {
    if (busy) return;
    setBusy(true);
    setError("");
    onBeforeRestart?.();
    try {
      await api.restartSystem();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <div className={overlay}>
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="winv-restart-title"
        className={`eacp-animate-pop w-full max-w-md overflow-hidden ${modalPanel}`}
      >
        <div className="flex items-start gap-3 border-b border-gray-200 p-5">
          <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-brand text-white">
            <Power className="h-5 w-5" aria-hidden />
          </span>
          <div className="min-w-0">
            <h2 id="winv-restart-title" className="text-base font-semibold tracking-tight text-gray-900">
              {tr(locale, "winVRestartTitle")}
            </h2>
            <p className="mt-1 text-sm leading-5 text-gray-500">{tr(locale, "winVRestartDesc")}</p>
          </div>
        </div>

        {error && (
          <div className="px-5 pt-4">
            <p role="alert" className="rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-xs leading-5 text-red-700">
              {error}
            </p>
          </div>
        )}

        <div className="flex items-center justify-end gap-2 border-t border-gray-200 bg-gray-50/60 px-5 py-3.5">
          <button type="button" className={buttonSecondary} disabled={busy} onClick={onClose}>
            {tr(locale, "winVRestartLater")}
          </button>
          <button type="button" className={buttonPrimary} disabled={busy} onClick={() => void restartNow()}>
            {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            {tr(locale, "winVRestartNow")}
          </button>
        </div>
      </div>
    </div>
  );
}
