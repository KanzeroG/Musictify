import { useEffect, useRef, useState } from "react";
import { cx } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import type { LyricLine, Lyrics } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { currentPosition, usePlayer } from "@/stores/player";

export function useLyrics(trackId: string | undefined) {
  const version = useLibrary((s) => s.version);
  return useAsync<Lyrics | null>(() => (trackId ? api.lyrics(trackId) : Promise.resolve(null)), [trackId, version]);
}

/** Index of the line active at `ms` (binary search; -1 before the first line). */
export function activeLine(lines: LyricLine[], ms: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].timeMs <= ms) {
      ans = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  return ans;
}

/** Re-render periodically while playing to follow the current line. */
function useActiveIndex(lines: LyricLine[]) {
  const status = usePlayer((s) => s.state?.status);
  usePlayer((s) => s.positionAt);
  const [, tick] = useState(0);
  useEffect(() => {
    if (status !== "playing" || lines.length === 0) return;
    const id = window.setInterval(() => !document.hidden && tick((t) => t + 1), 150);
    return () => window.clearInterval(id);
  }, [status, lines.length]);
  return activeLine(lines, currentPosition() + 150);
}

export function LyricsView({ lyrics, size = "lg", maxLines }: { lyrics: Lyrics; size?: "lg" | "sm"; maxLines?: number }) {
  const lines = lyrics.synced;
  const active = useActiveIndex(lines);
  const containerRef = useRef<HTMLDivElement>(null);
  const userScrolledAt = useRef(0);
  const seek = usePlayer((s) => s.seek);

  useEffect(() => {
    // The short preview never scrolls itself; scrollIntoView would move the panel around it.
    if (maxLines || active < 0 || Date.now() - userScrolledAt.current < 3000) return;
    const el = containerRef.current?.querySelector<HTMLElement>(`[data-line="${active}"]`);
    el?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [active, maxLines]);

  if (lines.length === 0) {
    return (
      <div className={cx("whitespace-pre-line font-bold text-fg/90", size === "lg" ? "text-2xl leading-relaxed" : "text-base leading-relaxed")}>
        {maxLines ? lyrics.plain.split("\n").slice(0, maxLines).join("\n") : lyrics.plain}
        <p className="mt-6 text-xs font-normal text-muted">These lyrics aren't time-synced.</p>
      </div>
    );
  }

  const shown = maxLines ? lines.slice(Math.max(0, active - 1), Math.max(0, active - 1) + maxLines) : lines;
  const offset = maxLines ? Math.max(0, active - 1) : 0;

  return (
    <div ref={containerRef} onWheel={() => (userScrolledAt.current = Date.now())} className={cx("font-bold", size === "lg" ? "space-y-3 text-[28px] leading-snug" : "space-y-1.5 text-lg leading-snug")}>
      {shown.map((l, i) => {
        const idx = i + offset;
        const state = idx === active ? "active" : idx < active ? "past" : "future";
        return (
          <button
            type="button"
            key={`${l.timeMs}-${idx}`}
            data-line={idx}
            onClick={() => seek(l.timeMs)}
            className={cx(
              "block w-full origin-left text-left transition-[color,scale] duration-300 ease-out",
              size === "lg" && (state === "active" ? "scale-100" : "scale-[0.96]"),
              // Lyrics sit on an artwork-coloured background, so colours are fixed white/black.
              state === "active" && "text-white",
              state === "past" && "text-white/60 hover:text-white/90",
              state === "future" && "text-white/40 hover:text-white/90",
            )}
          >
            {l.text || "♪"}
          </button>
        );
      })}
    </div>
  );
}
