import { useEffect, useState } from "react";
import { History, X } from "lucide-react";
import { api } from "../lib/api";
import { tr, type Locale } from "../lib/i18n";
import { formatExactTime } from "../lib/time";
import type { CopyEvent, HistoryItem } from "../types";
import { iconButton, inset, modalPanel, overlay } from "./ui";

interface Props {
  item: HistoryItem;
  locale: Locale;
  onClose: () => void;
}

/**
 * The copy timeline behind one item. The strip keeps a single card per content
 * and counts recopies on it; this panel is where that count resolves into
 * "when, from which app, on which device" — the traceability the card lost
 * when duplicates were merged.
 */
export function CopyHistoryModal({ item, locale, onClose }: Props) {
  const [events, setEvents] = useState<CopyEvent[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let disposed = false;
    api
      .getCopyEvents(item.id)
      .then((list) => {
        if (!disposed) setEvents(list);
      })
      .catch((err) => {
        if (!disposed) setError(String(err));
      })
      .finally(() => {
        if (!disposed) setLoading(false);
      });
    return () => {
      disposed = true;
    };
  }, [item.id]);

  // Capture phase: the modal is above the strip, so Escape must not also reach
  // the strip's own Escape handling.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      onClose();
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [onClose]);

  return (
    <div
      className={overlay}
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className={`${modalPanel} flex max-h-[calc(100vh-32px)] w-full max-w-lg flex-col`}>
        <header className="flex items-center gap-3 border-b border-gray-200 p-4">
          <span
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-blue-50 text-blue-600"
            aria-hidden
          >
            <History className="h-4 w-4" />
          </span>
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-sm font-semibold tracking-tight text-gray-900">
              {tr(locale, "copyHistory")}
            </h2>
            <p className="truncate text-xs text-gray-500">{tr(locale, "copyHistoryDesc")}</p>
          </div>
          <span className="shrink-0 rounded-lg border border-gray-200 bg-gray-50 px-2 py-0.5 text-xs font-medium text-gray-600">
            ×{item.useCount}
          </span>
          <button
            type="button"
            className={`h-8 w-8 ${iconButton}`}
            onClick={onClose}
            title="Esc"
            aria-label={tr(locale, "close")}
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </header>

        <div className="eacp-scroll min-h-0 flex-1 overflow-y-auto p-3">
          {loading ? (
            <div className={`flex items-center justify-center p-6 text-sm text-gray-500 ${inset}`}>
              …
            </div>
          ) : error ? (
            <div className="rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-700">
              {error}
            </div>
          ) : events.length === 0 ? (
            <div className={`flex items-center justify-center p-6 text-sm text-gray-500 ${inset}`}>
              {tr(locale, "copyHistoryEmpty")}
            </div>
          ) : (
            <ol className="flex flex-col">
              {events.map((event) => (
                <li
                  key={event.id}
                  className="flex items-center gap-3 border-b border-gray-100 px-2 py-2.5 last:border-b-0"
                >
                  <span className="w-40 shrink-0 text-xs tabular-nums text-gray-600">
                    {formatExactTime(event.copiedAt)}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-sm text-gray-900">
                    {event.sourceApp || tr(locale, "unknownSource")}
                  </span>
                  {event.deviceName && (
                    <span className="shrink-0 rounded-lg bg-gray-100 px-2 py-0.5 text-xs font-medium text-gray-600">
                      {event.deviceName}
                    </span>
                  )}
                </li>
              ))}
            </ol>
          )}
        </div>
      </div>
    </div>
  );
}
