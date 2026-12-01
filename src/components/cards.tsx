import { type ReactNode, useEffect, useState } from "react";
import { dominantColor } from "@/lib/artwork";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";
import { Artwork, PlayCircle, Skeleton, useElementWidth } from "./ui";

export interface CardProps {
  title: string;
  subtitle?: string;
  artworkId?: string | null;
  mosaic?: string[];
  round?: boolean;
  icon?: ReactNode;
  onOpen: () => void;
  /** Resolves the track ids to play from the play button. */
  getTrackIds?: () => Promise<string[]>;
  /** Custom play action (e.g. play a single track within its list). Overrides getTrackIds. */
  onPlay?: () => void;
  onContextMenu?: (e: React.MouseEvent) => void;
}

export function MediaCard({ title, subtitle, artworkId, mosaic, round, icon, onOpen, getTrackIds, onPlay, onContextMenu }: CardProps) {
  const play = async () => {
    if (onPlay) return onPlay();
    if (!getTrackIds) return;
    const ids = await getTrackIds();
    usePlayer.getState().playTracks(ids, 0);
  };
  return (
    <div
      role="link"
      tabIndex={0}
      className="card-in group rounded-md p-3 transition-colors hover:bg-hover focus-visible:bg-hover"
      onClick={onOpen}
      onKeyDown={(e) => e.key === "Enter" && onOpen()}
      onContextMenu={onContextMenu}
    >
      <div className="relative mb-3">
        <Artwork
          id={artworkId}
          mosaic={mosaic}
          alt=""
          icon={icon}
          className="card-art aspect-square w-full shadow-lg shadow-black/40"
          rounded={round ? "rounded-full" : "rounded-md"}
        />
        {(getTrackIds || onPlay) && (
          <div className="absolute bottom-2 right-2 translate-y-2 opacity-0 transition-all duration-200 group-hover:translate-y-0 group-hover:opacity-100 group-focus-visible:translate-y-0 group-focus-visible:opacity-100">
            <PlayCircle onClick={play} label={`Play ${title}`} />
          </div>
        )}
      </div>
      <div className="truncate font-semibold text-fg" title={title}>
        {title}
      </div>
      {subtitle && <div className="mt-1 line-clamp-2 text-sm text-muted">{subtitle}</div>}
    </div>
  );
}

/** Responsive grid. With `rows`, extra items are hidden (home-page shelves). */
export function CardGrid({ children, rows, min = 180 }: { children: ReactNode[]; rows?: number; min?: number }) {
  const [ref, width] = useElementWidth<HTMLDivElement>();
  const cols = Math.max(2, Math.floor((width + 8) / (min + 8)));
  const items = rows ? children.slice(0, cols * rows) : children;
  return (
    <div ref={ref} className="grid gap-2" style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}>
      {width > 0 && items}
    </div>
  );
}

export function CardSkeletons({ count = 6 }: { count?: number }) {
  return (
    <CardGrid rows={1}>
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="p-3">
          <Skeleton className="mb-3 aspect-square w-full" />
          <Skeleton className="mb-2 h-4 w-3/4" />
          <Skeleton className="h-3 w-1/2" />
        </div>
      ))}
    </CardGrid>
  );
}

export function Shelf({ title, onShowAll, children }: { title: string; onShowAll?: () => void; children: ReactNode }) {
  return (
    <section className="mb-8">
      <div className="mb-2 flex items-end justify-between px-3">
        <h2 className="text-2xl font-bold tracking-tight">
          {onShowAll ? (
            <button type="button" className="hover:underline" onClick={onShowAll}>
              {title}
            </button>
          ) : (
            title
          )}
        </h2>
        {onShowAll && (
          <button type="button" className="text-sm font-semibold text-muted hover:text-fg hover:underline" onClick={onShowAll}>
            Show all
          </button>
        )}
      </div>
      {children}
    </section>
  );
}

/** Background colour derived from artwork (when enabled in settings). */
export function useArtworkColor(artworkId: string | null | undefined, fallback = "#3a3f3d") {
  const enabled = useUi((s) => s.dynamicColors);
  const [color, setColor] = useState(fallback);
  useEffect(() => {
    let alive = true;
    if (!enabled || !artworkId) {
      setColor(fallback);
      return;
    }
    dominantColor(artworkId).then((c) => alive && setColor(c ?? fallback));
    return () => {
      alive = false;
    };
  }, [artworkId, enabled, fallback]);
  return color;
}

export function CollectionHeader({
  type,
  title,
  artworkId,
  mosaic,
  round,
  icon,
  meta,
  description,
  onArtworkClick,
}: {
  type: string;
  title: string;
  artworkId?: string | null;
  mosaic?: string[];
  round?: boolean;
  icon?: ReactNode;
  meta: ReactNode;
  description?: string;
  onArtworkClick?: () => void;
}) {
  const color = useArtworkColor(artworkId ?? mosaic?.[0]);
  // Scale with the header's own width (container query units) so short titles stay on one line
  // and long ones shrink instead of overflowing.
  const fontSize = title.length > 40 ? "clamp(1.75rem, 4.5cqi, 3rem)" : title.length > 18 ? "clamp(2rem, 6cqi, 4rem)" : "clamp(2.25rem, 8.5cqi, 5.5rem)";
  return (
    <header
      className="tint @container relative px-6 pb-6 pt-16"
      style={{ "--mt-tint": color, background: "linear-gradient(to bottom, var(--mt-tint), color-mix(in srgb, var(--mt-tint) 45%, var(--mt-surface)))" } as React.CSSProperties}
    >
      <div className="flex items-end gap-6">
        <button
          type="button"
          disabled={!onArtworkClick}
          onClick={onArtworkClick}
          aria-label={onArtworkClick ? "Change artwork" : undefined}
          className="shrink-0"
        >
          <Artwork
            id={artworkId}
            mosaic={mosaic}
            icon={icon}
            alt={title}
            className="h-[200px] w-[200px] shadow-2xl shadow-black/50 xl:h-[232px] xl:w-[232px]"
            rounded={round ? "rounded-full" : "rounded-md"}
          />
        </button>
        <div className="min-w-0 pb-1">
          <div className="text-sm font-medium text-white/90">{type}</div>
          <h1 className="my-2 line-clamp-2 pb-[0.12em] font-display font-black leading-[1.05] tracking-tight text-white [overflow-wrap:anywhere]" style={{ fontSize }} title={title}>
            {title}
          </h1>
          {description && <p className="mb-2 line-clamp-2 text-sm text-white/70">{description}</p>}
          <div className="flex flex-wrap items-center gap-1 text-sm text-white/90">{meta}</div>
        </div>
      </div>
    </header>
  );
}

/** Action row under a collection header (play, shuffle, like, more). */
export function ActionBar({ children }: { children: ReactNode }) {
  return <div className="flex items-center gap-6 px-6 py-5">{children}</div>;
}
