import { useVirtualizer } from "@tanstack/react-virtual";
import { ArrowDownCircle, Clock3, Cloud, MoreHorizontal } from "lucide-react";
import { createContext, memo, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { trackMenu } from "@/features/trackActions";
import { formatDuration, formatRelative } from "@/lib/format";
import type { SortField, Track } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";
import { LikeIcon } from "./motion";
import { Artwork, cx, EqualizerIcon, PlayGlyph, Tooltip, useElementWidth } from "./ui";

/** The main content scroll container; track lists virtualize against it. */
export const ScrollContext = createContext<React.RefObject<HTMLDivElement | null>>({ current: null });

export const TRACK_DRAG_TYPE = "application/x-musictify-tracks";

export interface TrackListProps {
  tracks: Track[];
  /** Show album column and artwork (false on album pages). */
  showAlbum?: boolean;
  showArtwork?: boolean;
  showDateAdded?: boolean;
  /** Playlist id: enables drag-reordering and "remove from playlist". */
  playlistId?: string;
  onReorder?: (positions: number[], to: number) => void;
  sort?: { field: SortField; descending: boolean; onChange: (field: SortField) => void };
  /** Number shown in the # column: index (default) or album track number. */
  numbering?: "index" | "trackNo";
}

const ROW_HEIGHT = 56;

export function TrackList({
  tracks,
  showAlbum = true,
  showArtwork = true,
  showDateAdded = false,
  playlistId,
  onReorder,
  sort,
  numbering = "index",
}: TrackListProps) {
  const scrollRef = useContext(ScrollContext);
  const listRef = useRef<HTMLDivElement>(null);
  const [wrapRef, width] = useElementWidth<HTMLDivElement>();
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const anchor = useRef<number | null>(null);
  const [dropAt, setDropAt] = useState<number | null>(null);
  const [scrollMargin, setScrollMargin] = useState(0);

  const currentId = usePlayer((s) => s.state?.current?.trackId);
  const playing = usePlayer((s) => s.state?.status === "playing");
  const ids = useMemo(() => tracks.map((t) => t.id), [tracks]);

  // Reset selection when the list content changes identity.
  useEffect(() => setSelected(new Set()), [ids]);

  useLayoutEffect(() => {
    const list = listRef.current;
    const scroller = scrollRef.current;
    if (!list || !scroller) return;
    const measure = () => setScrollMargin(list.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop);
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(scroller.firstElementChild ?? scroller);
    return () => ro.disconnect();
  }, [scrollRef]);

  const virtualizer = useVirtualizer({
    count: tracks.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 12,
    scrollMargin,
  });

  const showAlbumCol = showAlbum && width > 640;
  const showDateCol = showDateAdded && width > 860;
  const columns = [
    "48px",
    "minmax(160px, 4fr)",
    showAlbumCol ? "minmax(120px, 3fr)" : null,
    showDateCol ? "minmax(110px, 2fr)" : null,
    "120px",
  ]
    .filter(Boolean)
    .join(" ");

  const play = useCallback(
    (index: number) => {
      const t = tracks[index];
      if (!t?.playable) return;
      if (t.id === currentId) {
        usePlayer.getState().toggle();
        return;
      }
      usePlayer.getState().playTracks(ids, index);
    },
    [tracks, ids, currentId],
  );

  const onRowClick = (e: React.MouseEvent, index: number) => {
    setSelected((prev) => {
      if (e.shiftKey && anchor.current != null) {
        const [a, b] = [Math.min(anchor.current, index), Math.max(anchor.current, index)];
        const next = e.ctrlKey || e.metaKey ? new Set(prev) : new Set<number>();
        for (let i = a; i <= b; i++) next.add(i);
        return next;
      }
      anchor.current = index;
      if (e.ctrlKey || e.metaKey) {
        const next = new Set(prev);
        if (next.has(index)) next.delete(index);
        else next.add(index);
        return next;
      }
      return new Set([index]);
    });
  };

  const openMenu = (e: React.MouseEvent, index: number) => {
    e.preventDefault();
    e.stopPropagation();
    let sel = selected;
    if (!sel.has(index)) {
      sel = new Set([index]);
      setSelected(sel);
      anchor.current = index;
    }
    const positions = [...sel].sort((a, b) => a - b);
    useUi.getState().openMenu({
      x: e.clientX,
      y: e.clientY,
      items: trackMenu({
        tracks: positions.map((i) => tracks[i]),
        context: ids,
        playlist: playlistId ? { id: playlistId, positions } : undefined,
      }),
    });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    const focused = anchor.current;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setSelected(new Set(tracks.map((_, i) => i)));
    } else if (e.key === "Enter" && focused != null) {
      play(focused);
    } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && tracks.length) {
      e.preventDefault();
      const next = Math.max(0, Math.min(tracks.length - 1, (focused ?? -1) + (e.key === "ArrowDown" ? 1 : -1)));
      anchor.current = next;
      setSelected(new Set([next]));
      virtualizer.scrollToIndex(next, { align: "auto" });
    } else if (e.key === "Escape") {
      setSelected(new Set());
    }
  };

  // ---- drag & drop ----
  const onDragStart = (e: React.DragEvent, index: number) => {
    let sel = selected;
    if (!sel.has(index)) {
      sel = new Set([index]);
      setSelected(sel);
    }
    const positions = [...sel].sort((a, b) => a - b);
    e.dataTransfer.effectAllowed = "copyMove";
    e.dataTransfer.setData(TRACK_DRAG_TYPE, JSON.stringify({ ids: positions.map((i) => tracks[i].id), positions, playlistId }));
    e.dataTransfer.setData("text/plain", positions.map((i) => `${tracks[i].artistName} – ${tracks[i].title}`).join("\n"));
  };
  const onDragOver = (e: React.DragEvent, index: number) => {
    if (!onReorder || !e.dataTransfer.types.includes(TRACK_DRAG_TYPE)) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    setDropAt(e.clientY < r.top + r.height / 2 ? index : index + 1);
  };
  const onDrop = (e: React.DragEvent) => {
    if (!onReorder || dropAt == null) return;
    e.preventDefault();
    try {
      const data = JSON.parse(e.dataTransfer.getData(TRACK_DRAG_TYPE)) as { positions: number[]; playlistId?: string };
      if (data.playlistId === playlistId) {
        const before = data.positions.filter((p) => p < dropAt).length;
        onReorder(data.positions, dropAt - before);
      }
    } finally {
      setDropAt(null);
    }
  };

  const header = (
    <div
      className="sticky top-0 z-[5] grid h-9 items-center gap-4 border-b border-line bg-surface px-4 text-xs font-medium uppercase tracking-wider text-muted"
      style={{ gridTemplateColumns: columns }}
    >
      <span className="text-right">#</span>
      <SortHeader label="Title" field="title" sort={sort} />
      {showAlbumCol && <SortHeader label="Album" field="album" sort={sort} />}
      {showDateCol && <SortHeader label="Date added" field="dateAdded" sort={sort} />}
      <span className="flex justify-end pr-8">
        <Tooltip label="Duration">
          <button type="button" aria-label="Sort by duration" disabled={!sort} onClick={() => sort?.onChange("duration")}>
            <Clock3 size={16} />
          </button>
        </Tooltip>
      </span>
    </div>
  );

  return (
    <div ref={wrapRef} onKeyDown={onKeyDown}>
      {header}
      <div
        ref={listRef}
        role="grid"
        aria-rowcount={tracks.length}
        tabIndex={0}
        className="relative mt-2 outline-none"
        style={{ height: virtualizer.getTotalSize() }}
        onDragLeave={(e) => {
          if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) setDropAt(null);
        }}
        onDrop={onDrop}
      >
        {virtualizer.getVirtualItems().map((v) => {
          const t = tracks[v.index];
          return (
            <TrackRow
              key={`${t.id}-${v.index}`}
              track={t}
              index={v.index}
              number={numbering === "trackNo" ? (t.trackNo ?? v.index + 1) : v.index + 1}
              top={v.start - scrollMargin}
              columns={columns}
              showAlbum={showAlbumCol}
              showDate={showDateCol}
              showArtwork={showArtwork}
              selected={selected.has(v.index)}
              current={t.id === currentId}
              playing={playing}
              dropBefore={dropAt === v.index}
              dropAfter={dropAt === tracks.length && v.index === tracks.length - 1}
              onClick={onRowClick}
              onPlay={play}
              onMenu={openMenu}
              onDragStart={onDragStart}
              onDragOver={onDragOver}
            />
          );
        })}
      </div>
    </div>
  );
}

function SortHeader({ label, field, sort }: { label: string; field: SortField; sort?: TrackListProps["sort"] }) {
  if (!sort) return <span className="truncate">{label}</span>;
  const active = sort.field === field;
  return (
    <button type="button" className={cx("truncate text-left uppercase hover:text-fg", active && "text-accent")} onClick={() => sort.onChange(field)}>
      {label}
      {active && <span aria-hidden> {sort.descending ? "▾" : "▴"}</span>}
    </button>
  );
}

interface RowProps {
  track: Track;
  index: number;
  number: number;
  top: number;
  columns: string;
  showAlbum: boolean;
  showDate: boolean;
  showArtwork: boolean;
  selected: boolean;
  current: boolean;
  playing: boolean;
  dropBefore: boolean;
  dropAfter: boolean;
  onClick: (e: React.MouseEvent, index: number) => void;
  onPlay: (index: number) => void;
  onMenu: (e: React.MouseEvent, index: number) => void;
  onDragStart: (e: React.DragEvent, index: number) => void;
  onDragOver: (e: React.DragEvent, index: number) => void;
}

const TrackRow = memo(function TrackRow(p: RowProps) {
  const { track: t, index } = p;
  const navigate = useUi((s) => s.navigate);
  const toggleLike = useLibrary((s) => s.toggleLike);
  const [liked, setLiked] = useState(t.liked);
  useEffect(() => setLiked(t.liked), [t.liked]);

  return (
    <div
      role="row"
      aria-selected={p.selected}
      draggable
      className={cx(
        "group absolute left-0 grid w-full items-center gap-4 rounded-md px-4 text-sm",
        p.selected ? "bg-active" : "hover:bg-hover",
        !t.playable && "opacity-50",
      )}
      style={{ top: p.top, height: ROW_HEIGHT, gridTemplateColumns: p.columns }}
      onClick={(e) => p.onClick(e, index)}
      onDoubleClick={() => p.onPlay(index)}
      onContextMenu={(e) => p.onMenu(e, index)}
      onDragStart={(e) => p.onDragStart(e, index)}
      onDragOver={(e) => p.onDragOver(e, index)}
    >
      {p.dropBefore && <div className="pointer-events-none absolute -top-px left-2 right-2 h-0.5 rounded bg-accent" />}
      {p.dropAfter && <div className="pointer-events-none absolute -bottom-px left-2 right-2 h-0.5 rounded bg-accent" />}

      <div className="relative flex justify-end tabular text-muted">
        <span className={cx("group-hover:invisible", p.current && "text-accent")}>
          {p.current ? <EqualizerIcon playing={p.playing} /> : p.number}
        </span>
        <button
          type="button"
          aria-label={p.current && p.playing ? `Pause ${t.title}` : `Play ${t.title}`}
          className="invisible absolute right-0 top-1/2 -translate-y-1/2 text-fg group-hover:visible"
          onClick={(e) => {
            e.stopPropagation();
            p.onPlay(index);
          }}
        >
          {p.current && p.playing ? (
            <svg width={14} height={14} viewBox="0 0 16 16" fill="currentColor" aria-hidden>
              <rect x="3" y="2" width="3.6" height="12" rx="1" />
              <rect x="9.4" y="2" width="3.6" height="12" rx="1" />
            </svg>
          ) : (
            <PlayGlyph size={14} />
          )}
        </button>
      </div>

      <div className="flex min-w-0 items-center gap-3">
        {p.showArtwork && <Artwork id={t.artworkId} className="h-10 w-10" />}
        <div className="min-w-0">
          <div className={cx("truncate text-base leading-tight", p.current ? "text-accent" : "text-fg")} title={t.title}>
            {t.title}
          </div>
          <div className="truncate text-sm text-muted">
            {t.download === "offline" && (
              <span className="mr-1 inline-flex align-[-2px] text-accent" title="Downloaded for offline playback" aria-label="Downloaded">
                <ArrowDownCircle size={14} fill="currentColor" className="[&>path]:stroke-surface" />
              </span>
            )}
            {t.inCloud && !t.localFile && (
              <span className="mr-1 inline-flex align-[-2px] text-muted" title="Stored in your cloud — streams when played" aria-label="In cloud">
                <Cloud size={14} />
              </span>
            )}
            {!t.playable && (
              <span className="mr-1.5 rounded-sm bg-surface-2 px-1 text-[10px] font-bold uppercase text-muted" title="This format can't be played yet">
                Unsupported
              </span>
            )}
            <button
              type="button"
              className="hover:text-fg hover:underline"
              onClick={(e) => {
                e.stopPropagation();
                navigate({ name: "artist", id: t.artistId });
              }}
            >
              {t.artistName}
            </button>
          </div>
        </div>
      </div>

      {p.showAlbum && (
        <div className="min-w-0 truncate text-muted">
          {t.albumId ? (
            <button
              type="button"
              className="truncate hover:text-fg hover:underline"
              onClick={(e) => {
                e.stopPropagation();
                navigate({ name: "album", id: t.albumId as string });
              }}
            >
              {t.albumTitle}
            </button>
          ) : null}
        </div>
      )}
      {p.showDate && <div className="truncate text-muted">{formatRelative(t.addedAt)}</div>}

      <div className="flex items-center justify-end gap-3 text-muted">
        <button
          type="button"
          aria-label={liked ? "Remove from Liked Songs" : "Save to Liked Songs"}
          className={cx(liked ? "text-accent" : "invisible hover:text-fg group-hover:visible")}
          onClick={async (e) => {
            e.stopPropagation();
            setLiked(await toggleLike({ id: t.id, liked }));
          }}
        >
          <LikeIcon key={t.id} liked={liked} size={16} />
        </button>
        <span className="w-10 text-right tabular">{formatDuration(t.durationMs)}</span>
        <button
          type="button"
          aria-label={`More options for ${t.title}`}
          className="invisible hover:text-fg group-hover:visible"
          onClick={(e) => p.onMenu(e, index)}
        >
          <MoreHorizontal size={18} />
        </button>
      </div>
    </div>
  );
});
