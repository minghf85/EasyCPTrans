import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { focusRing } from "./ui";

interface StripScrubberProps {
  scrollerRef: RefObject<HTMLDivElement | null>;
  /** Re-measure whenever the strip's content changes. */
  revision: string;
  start: number;
  end: number;
  total: number;
  page: number;
  pageCount: number;
  label: string;
  pageLabel: string;
  onPageChange: (page: number) => void;
}

interface Metrics {
  thumbLeft: number;
  thumbWidth: number;
  maxScroll: number;
  scrollLeft: number;
}

const INITIAL: Metrics = { thumbLeft: 0, thumbWidth: 0, maxScroll: 0, scrollLeft: 0 };

/**
 * The strip's scroll control. It replaces the native bar with a slim dock: a
 * live range readout, a horizontal scrollbar, and an editable page number for
 * jumping. The bar is a real scrollbar for assistive tech and the keyboard.
 */
export function StripScrubber({
  scrollerRef,
  revision,
  start,
  end,
  total,
  page,
  pageCount,
  label,
  pageLabel,
  onPageChange,
}: StripScrubberProps) {
  const trackRef = useRef<HTMLDivElement | null>(null);
  const frameRef = useRef(0);
  const draggingRef = useRef(false);
  const dragOffsetRef = useRef(0);
  const escapeRef = useRef(false);
  const [dragging, setDragging] = useState(false);
  const [metrics, setMetrics] = useState<Metrics>(INITIAL);
  const [pageDraft, setPageDraft] = useState<string | null>(null);

  const measure = useCallback(() => {
    const scroller = scrollerRef.current;
    const track = trackRef.current;
    if (!scroller || !track) return;
    const trackWidth = track.clientWidth;
    const viewport = scroller.clientWidth;
    const content = scroller.scrollWidth;
    const maxScroll = Math.max(0, content - viewport);
    const scrollable = maxScroll > 0 && trackWidth > 0;
    const thumbWidth = scrollable
      ? Math.max(28, Math.min(trackWidth, (viewport / content) * trackWidth))
      : trackWidth;
    const travel = Math.max(0, trackWidth - thumbWidth);
    const next: Metrics = {
      thumbLeft: scrollable ? (scroller.scrollLeft / maxScroll) * travel : 0,
      thumbWidth,
      maxScroll,
      scrollLeft: scroller.scrollLeft,
    };
    setMetrics((prev) =>
      prev.thumbLeft === next.thumbLeft &&
      prev.thumbWidth === next.thumbWidth &&
      prev.maxScroll === next.maxScroll &&
      prev.scrollLeft === next.scrollLeft
        ? prev
        : next,
    );
  }, [scrollerRef]);

  const scheduleMeasure = useCallback(() => {
    cancelAnimationFrame(frameRef.current);
    frameRef.current = requestAnimationFrame(measure);
  }, [measure]);

  useEffect(() => {
    const scroller = scrollerRef.current;
    if (!scroller) return;
    scheduleMeasure();
    scroller.addEventListener("scroll", scheduleMeasure, { passive: true });
    const observer = new ResizeObserver(scheduleMeasure);
    observer.observe(scroller);
    if (trackRef.current) observer.observe(trackRef.current);
    window.addEventListener("resize", scheduleMeasure);
    return () => {
      cancelAnimationFrame(frameRef.current);
      scroller.removeEventListener("scroll", scheduleMeasure);
      observer.disconnect();
      window.removeEventListener("resize", scheduleMeasure);
    };
  }, [scrollerRef, scheduleMeasure]);

  useEffect(() => {
    scheduleMeasure();
  }, [revision, scheduleMeasure]);

  const seek = (clientX: number, grabOffset: number) => {
    const scroller = scrollerRef.current;
    const track = trackRef.current;
    if (!scroller || !track) return;
    const rect = track.getBoundingClientRect();
    const maxScroll = scroller.scrollWidth - scroller.clientWidth;
    if (rect.width <= 0 || maxScroll <= 0) return;
    const thumbWidth = Math.max(
      28,
      Math.min(rect.width, (scroller.clientWidth / scroller.scrollWidth) * rect.width),
    );
    const travel = Math.max(1, rect.width - thumbWidth);
    const thumbCenter = Math.min(rect.width, Math.max(0, clientX - rect.left - grabOffset));
    const ratio = Math.min(1, Math.max(0, (thumbCenter - thumbWidth / 2) / travel));
    scroller.scrollLeft = ratio * maxScroll;
  };

  const handlePointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || metrics.maxScroll <= 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const localX = event.clientX - event.currentTarget.getBoundingClientRect().left;
    const onThumb =
      localX >= metrics.thumbLeft && localX <= metrics.thumbLeft + metrics.thumbWidth;
    dragOffsetRef.current = onThumb
      ? localX - (metrics.thumbLeft + metrics.thumbWidth / 2)
      : 0;
    draggingRef.current = true;
    setDragging(true);
    seek(event.clientX, dragOffsetRef.current);
  };

  const handlePointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!draggingRef.current) return;
    seek(event.clientX, dragOffsetRef.current);
  };

  const endDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!draggingRef.current) return;
    draggingRef.current = false;
    setDragging(false);
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };

  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const scroller = scrollerRef.current;
    if (!scroller) return;
    const jump = Math.max(120, scroller.clientWidth * 0.8);
    let left: number;
    switch (event.key) {
      case "ArrowLeft":
        left = scroller.scrollLeft - 80;
        break;
      case "ArrowRight":
        left = scroller.scrollLeft + 80;
        break;
      case "PageUp":
        left = scroller.scrollLeft - jump;
        break;
      case "PageDown":
        left = scroller.scrollLeft + jump;
        break;
      case "Home":
        left = 0;
        break;
      case "End":
        left = scroller.scrollWidth;
        break;
      default:
        return;
    }
    event.preventDefault();
    scroller.scrollTo({ left, behavior: "smooth" });
  };

  const scrollable = metrics.maxScroll > 0;
  const thumbStyle: CSSProperties = {
    left: metrics.thumbLeft,
    width: metrics.thumbWidth,
  };

  return (
    <div className="absolute inset-x-5 bottom-3 z-20 flex h-8 items-center gap-3">
      <span className="shrink-0 text-[10px] font-semibold leading-none tabular-nums text-gray-500">
        {start}–{end}
        <span className="ml-1 font-medium text-gray-400">/ {total}</span>
      </span>

      <div
        ref={trackRef}
        role="scrollbar"
        aria-orientation="horizontal"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={Math.round(metrics.maxScroll)}
        aria-valuenow={Math.round(metrics.scrollLeft)}
        aria-disabled={!scrollable}
        tabIndex={scrollable ? 0 : -1}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onLostPointerCapture={() => {
          draggingRef.current = false;
          setDragging(false);
        }}
        onKeyDown={handleKeyDown}
        className={`group relative h-6 flex-1 touch-none rounded-full ${focusRing} ${
          scrollable ? "cursor-pointer" : "cursor-default"
        }`}
      >
        <span
          className="absolute inset-x-0 top-1/2 h-[3px] -translate-y-1/2 rounded-full bg-gray-200/80"
          aria-hidden
        />
        <span
          className={`absolute top-1/2 -translate-y-1/2 rounded-full bg-brand shadow-[0_1px_3px_rgb(var(--brand)/0.35)] transition-[height] duration-150 ${
            dragging ? "h-3.5" : "h-2.5 group-hover:h-3.5"
          } ${scrollable ? "opacity-100" : "opacity-0"}`}
          style={thumbStyle}
          aria-hidden
        />
      </div>

      {pageCount > 1 && (
        <label className="flex shrink-0 items-center gap-1 text-[10px] font-semibold leading-none tabular-nums text-gray-400">
          <input
            type="text"
            inputMode="numeric"
            autoComplete="off"
            spellCheck={false}
            aria-label={pageLabel}
            title={pageLabel}
            value={pageDraft ?? String(page + 1)}
            onFocus={(event) => {
              setPageDraft(String(page + 1));
              event.currentTarget.select();
            }}
            onChange={(event) => setPageDraft(event.currentTarget.value.replace(/\D/g, ""))}
            onBlur={(event) => {
              const raw = event.currentTarget.value;
              setPageDraft(null);
              if (escapeRef.current) {
                escapeRef.current = false;
                return;
              }
              const requested = Number.parseInt(raw, 10);
              if (!Number.isFinite(requested)) return;
              const next = Math.min(pageCount, Math.max(1, requested)) - 1;
              if (next !== page) onPageChange(next);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                event.currentTarget.blur();
              } else if (event.key === "Escape") {
                event.preventDefault();
                escapeRef.current = true;
                setPageDraft(null);
                event.currentTarget.blur();
              }
            }}
            className="w-8 rounded-md border border-gray-200/80 bg-surface/70 px-1 py-1 text-center text-[10px] font-semibold leading-none tabular-nums text-gray-600 transition-[border-color,box-shadow] hover:border-gray-300 focus:border-blue-500 focus:outline-none focus:ring-2 focus:ring-blue-500/25"
          />
          <span aria-hidden>/</span>
          <span>{pageCount}</span>
        </label>
      )}
    </div>
  );
}
