import { useState } from "react";
import { Database, Loader2 } from "lucide-react";
import { tr, type Locale } from "../lib/i18n";
import { buttonPrimary, buttonSecondary, modalPanel, overlay } from "./ui";

interface Props {
  /** How many history records the upgrade will touch. */
  itemCount: number;
  locale: Locale;
  /** Resolves once Rust has backed the database up and migrated it. */
  onApply: () => Promise<void>;
  /** Closes the app so the database stays untouched. */
  onQuit: () => void;
}

/**
 * First-run consent for the schema upgrade.
 *
 * The upgrade rewrites user data (it backfills a timeline entry per record),
 * so it only runs on an explicit yes. Declining quits: the app cannot record
 * against the old schema, and silently degrading would be worse than saying so.
 * Deliberately not dismissible — backdrop clicks and Escape do nothing.
 */
export function MigrationModal({ itemCount, locale, onApply, onQuit }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const handleApply = async () => {
    setBusy(true);
    setError(null);
    try {
      await onApply();
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  };

  return (
    <div className={overlay}>
      <div className={`${modalPanel} w-full max-w-md`}>
        <header className="flex items-center gap-3 border-b border-gray-200 p-4">
          <span
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-50 text-blue-600"
            aria-hidden
          >
            <Database className="h-4 w-4" />
          </span>
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-sm font-semibold tracking-tight text-gray-900">
              {tr(locale, "migrationTitle")}
            </h2>
            <p className="truncate text-xs text-gray-500">
              {itemCount.toLocaleString()} {tr(locale, "migrationItems")}
            </p>
          </div>
        </header>

        <div className="flex flex-col gap-3 p-4">
          <p className="text-sm leading-6 text-gray-700">{tr(locale, "migrationDesc")}</p>
          <p className="text-xs text-gray-500">{tr(locale, "migrationBackupNote")}</p>
          {error && (
            <p role="alert" className="rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700">
              {error}
            </p>
          )}
        </div>

        <footer className="flex items-center justify-end gap-2 border-t border-gray-200 p-4">
          <button type="button" className={buttonSecondary} onClick={onQuit} disabled={busy}>
            {tr(locale, "migrationQuit")}
          </button>
          <button type="button" className={buttonPrimary} onClick={() => void handleApply()} disabled={busy}>
            {busy ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <Database className="h-4 w-4" aria-hidden />
            )}
            {busy ? tr(locale, "migrationApplying") : tr(locale, "migrationApply")}
          </button>
        </footer>
      </div>
    </div>
  );
}
