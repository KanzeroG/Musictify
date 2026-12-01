// Motion primitives shared across layouts. Timings and keyframes live in styles/index.css.
import { Heart } from "lucide-react";
import { useEffect, useState } from "react";
import { useUi } from "@/stores/ui";
import { Artwork, cx, PauseGlyph, PlayGlyph } from "./ui";

function prefersReducedMotion() {
  return useUi.getState().reduceMotion || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** Keeps an element mounted for `exitMs` after `open` turns false so it can animate out. */
export function usePresence(open: boolean, exitMs: number) {
  const [mounted, setMounted] = useState(open);
  if (open && !mounted) setMounted(true);
  useEffect(() => {
    if (open || !mounted) return;
    const id = window.setTimeout(() => setMounted(false), prefersReducedMotion() ? 0 : exitMs);
    return () => window.clearTimeout(id);
  }, [open, mounted, exitMs]);
  return { mounted: open || mounted, closing: !open && mounted };
}

/** Play and pause glyphs stacked so one morphs into the other. */
export function PlayPauseGlyph({ playing, size }: { playing: boolean; size: number }) {
  return (
    <span className="relative block" style={{ width: size, height: size }} aria-hidden>
      <span className={cx("glyph-layer", playing && "glyph-hidden")}>
        <PlayGlyph size={size} />
      </span>
      <span className={cx("glyph-layer", !playing && "glyph-hidden")}>
        <PauseGlyph size={size} />
      </span>
    </span>
  );
}

/** Heart that pops when it becomes liked (but not when it first renders as liked). */
export function LikeIcon({ liked, size }: { liked: boolean; size: number }) {
  const [was, setWas] = useState(liked);
  const [pop, setPop] = useState(false);
  if (was !== liked) {
    setWas(liked);
    setPop(liked);
  }
  return <Heart size={size} fill={liked ? "currentColor" : "none"} className={pop ? "like-pop" : undefined} onAnimationEnd={() => setPop(false)} />;
}

/** Artwork that crossfades when its id changes. Tracks from the same album do not flicker. */
export function CoverArt({ id, alt, className, rounded = "rounded" }: { id?: string | null; alt?: string; className?: string; rounded?: string }) {
  const [current, setCurrent] = useState(id);
  const [previous, setPrevious] = useState<{ id?: string | null } | null>(null);
  if (id !== current) {
    setPrevious({ id: current });
    setCurrent(id);
  }
  return (
    <div className={cx("relative shrink-0 overflow-hidden", rounded, className)}>
      {previous && (
        <div className="absolute inset-0" aria-hidden>
          <Artwork id={previous.id} className="h-full w-full" rounded="" />
        </div>
      )}
      <div key={current ?? "none"} className={cx("absolute inset-0", previous && "cover-in")} onAnimationEnd={() => setPrevious(null)}>
        <Artwork id={current} alt={alt} className="h-full w-full" rounded="" />
      </div>
    </div>
  );
}
