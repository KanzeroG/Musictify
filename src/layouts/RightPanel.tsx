import { MoreHorizontal, X } from "lucide-react";
import { useRef } from "react";
import { useArtworkColor } from "@/components/cards";
import { CoverArt, LikeIcon } from "@/components/motion";
import { Artwork, cx, IconButton, ResizeHandle } from "@/components/ui";
import { LyricsView, useLyrics } from "@/features/lyrics";
import { trackMenu } from "@/features/trackActions";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import { formatDuration } from "@/lib/format";
import type { QueueItem, Track } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";

const MIN_W = 280;
const MAX_W = 480;

export function RightPanel() {
  const panel = useUi((s) => s.rightPanel);
  const width = useUi((s) => s.rightPanelWidth);
  const startW = useRef(width);
  const hasTrack = usePlayer((s) => !!s.state?.current);
  // Like other desktop players, the Now Playing panel only takes space once something is loaded.
  if (!panel || (panel === "nowPlaying" && !hasTrack)) return null;
  return (
    <aside aria-label={panel === "queue" ? "Queue" : "Now playing"} className={cx(
        "panel-in relative flex h-full shrink-0 flex-col overflow-hidden rounded-[var(--radius-panel)] bg-surface",
        // Narrow windows: the queue floats over the page and Now Playing gives its space back.
        panel === "queue" ? "max-[1000px]:absolute max-[1000px]:right-2 max-[1000px]:z-40 max-[1000px]:shadow-2xl max-[1000px]:shadow-black/60" : "max-[1000px]:hidden",
      )} style={{ width }}>
      <ResizeHandle
        side="left"
        label="Resize panel"
        onResize={(dx, done) => {
          const w = Math.max(MIN_W, Math.min(MAX_W, startW.current - dx));
          if (done) {
            useUi.getState().setRightPanelWidth(w);
            startW.current = w;
          } else useUi.setState({ rightPanelWidth: w });
        }}
      />
      <div key={panel} className="fade-only flex min-h-0 flex-1 flex-col">
        {panel === "queue" ? <QueuePanel /> : <NowPlayingPanel />}
      </div>
    </aside>
  );
}

function PanelHeader({ title, onClose }: { title: string; onClose: () => void }) {
  return (
    <div className="flex h-14 shrink-0 items-center justify-between px-4">
      <h2 className="truncate font-bold">{title}</h2>
      <IconButton label="Close" size="sm" onClick={onClose}>
        <X size={18} />
      </IconButton>
    </div>
  );
}

function NowPlayingPanel() {
  const track = usePlayer((s) => s.currentTrack);
  const toggle = useUi((s) => s.toggleRightPanel);
  const navigate = useUi((s) => s.navigate);
  const toggleLike = useLibrary((s) => s.toggleLike);
  const lyrics = useLyrics(track?.id);
  const related = useAsync(() => (track ? api.related(track.id, 5) : Promise.resolve([] as Track[])), [track?.id]);
  const nextUp = usePlayer((s) => s.state?.upNext[0] ?? s.state?.contextUpcoming[0] ?? null);
  const color = useArtworkColor(track?.artworkId, "#2a2e2d");

  if (!track) {
    return (
      <>
        <PanelHeader title="Now playing" onClose={() => toggle("nowPlaying")} />
        <div className="px-6 py-10 text-center text-sm text-muted">Nothing is playing. Pick a song from your library to get started.</div>
      </>
    );
  }

  return (
    <>
      <PanelHeader title={track.albumTitle ?? track.title} onClose={() => toggle("nowPlaying")} />
      <div className="scroll-area flex-1 px-4 pb-4">
        <CoverArt id={track.artworkId} alt={track.title} className="aspect-square w-full shadow-xl shadow-black/40" rounded="rounded-lg" />
        <div className="mt-4 flex items-start gap-2">
          <div key={track.id} className="min-w-0 flex-1 animate-in">
            <button type="button" className="block max-w-full truncate text-2xl font-bold hover:underline" onClick={() => track.albumId && navigate({ name: "album", id: track.albumId })}>
              {track.title}
            </button>
            <button type="button" className="block max-w-full truncate text-muted hover:text-fg hover:underline" onClick={() => navigate({ name: "artist", id: track.artistId })}>
              {track.artistName}
            </button>
          </div>
          <IconButton label={track.liked ? "Remove from Liked Songs" : "Save to Liked Songs"} onClick={() => toggleLike(track)} className={track.liked ? "!text-accent" : ""}>
            <LikeIcon key={track.id} liked={track.liked} size={20} />
          </IconButton>
          <IconButton label="More options" onClick={(e) => useUi.getState().openMenu({ x: e.clientX, y: e.clientY, items: trackMenu({ tracks: [track] }) })}>
            <MoreHorizontal size={20} />
          </IconButton>
        </div>

        {lyrics.data && (
          <section className="mt-6 overflow-hidden rounded-lg p-4 transition-[background-color] duration-700" style={{ backgroundColor: color }}>
            <div className="mb-3 flex items-center justify-between">
              <h3 className="font-bold text-white">Lyrics</h3>
              <button type="button" className="text-sm font-bold text-white/80 hover:text-white hover:underline" onClick={() => navigate({ name: "lyrics" })}>
                Show lyrics
              </button>
            </div>
            <div className="max-h-56 overflow-hidden">
              <LyricsView lyrics={lyrics.data} size="sm" maxLines={6} />
            </div>
          </section>
        )}

        <section className="mt-4 rounded-lg bg-surface-2 p-4">
          <h3 className="mb-3 font-bold">About this track</h3>
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
            {track.albumTitle && <Info label="Album" value={track.albumTitle} />}
            {track.year && <Info label="Year" value={String(track.year)} />}
            {track.genre && <Info label="Genre" value={track.genre} />}
            <Info label="Format" value={[track.codec, track.bitrateKbps && `${track.bitrateKbps} kbps`, track.sampleRate && `${(track.sampleRate / 1000).toFixed(1)} kHz`].filter(Boolean).join(" · ")} />
            <Info label="Plays" value={track.playCount.toLocaleString()} />
          </dl>
        </section>

        {nextUp && (
          <section className="mt-4 rounded-lg bg-surface-2 p-4">
            <div className="mb-2 flex items-center justify-between">
              <h3 className="font-bold">Next in queue</h3>
              <button type="button" className="text-sm font-bold text-muted hover:text-fg hover:underline" onClick={() => toggle("queue")}>
                Open queue
              </button>
            </div>
            <QueueRows items={[nextUp]} />
          </section>
        )}

        {related.data && related.data.length > 0 && (
          <section className="mt-4 rounded-lg bg-surface-2 p-4">
            <h3 className="mb-2 font-bold">Related in your library</h3>
            {related.data.map((t) => (
              <MiniTrack key={t.id} track={t} onPlay={() => usePlayer.getState().playTracks(related.data!.map((x) => x.id), related.data!.indexOf(t))} />
            ))}
          </section>
        )}
      </div>
    </>
  );
}

function Info({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="truncate text-fg">{value || "—"}</dd>
    </>
  );
}

function MiniTrack({ track, onPlay, active }: { track: Pick<Track, "id" | "title" | "artistName" | "artworkId" | "durationMs">; onPlay: () => void; active?: boolean }) {
  return (
    <button type="button" onDoubleClick={onPlay} onClick={onPlay} className="flex w-full items-center gap-3 rounded-md p-1.5 text-left hover:bg-hover">
      <Artwork id={track.artworkId} className="h-10 w-10" />
      <div className="min-w-0 flex-1">
        <div className={cx("truncate text-sm", active ? "text-accent" : "text-fg")}>{track.title}</div>
        <div className="truncate text-xs text-muted">{track.artistName}</div>
      </div>
      <span className="text-xs tabular text-muted">{formatDuration(track.durationMs)}</span>
    </button>
  );
}

/** Rows for queue items; resolves track metadata by id. */
function QueueRows({ items, onPlay, onRemove }: { items: QueueItem[]; onPlay?: (i: number) => void; onRemove?: (i: number) => void }) {
  const ids = items.map((i) => i.trackId);
  const key = ids.join(",");
  const tracks = useAsync(() => api.tracksByIds(ids), [key]);
  const byId = new Map((tracks.data ?? []).map((t) => [t.id, t]));
  return (
    <div>
      {items.map((it, i) => {
        const t = byId.get(it.trackId);
        if (!t) return <div key={`${it.trackId}-${i}`} className="h-[52px]" />;
        return (
          <div key={`${it.trackId}-${i}`} className="group relative">
            <MiniTrack track={t} onPlay={() => onPlay?.(i)} />
            {onRemove && (
              <button
                type="button"
                aria-label={`Remove ${t.title} from queue`}
                className="absolute right-12 top-1/2 hidden -translate-y-1/2 text-muted hover:text-fg group-hover:block"
                onClick={() => onRemove(i)}
              >
                <X size={16} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}

function QueuePanel() {
  const toggle = useUi((s) => s.toggleRightPanel);
  const track = usePlayer((s) => s.currentTrack);
  const upNext = usePlayer((s) => s.state?.upNext ?? []);
  const upcoming = usePlayer((s) => s.state?.contextUpcoming ?? []);
  const send = api.command;

  return (
    <>
      <PanelHeader title="Queue" onClose={() => toggle("queue")} />
      <div className="scroll-area flex-1 px-3 pb-4">
        {!track && upNext.length === 0 && <p className="px-2 py-8 text-center text-sm text-muted">Your queue is empty. Use “Add to queue” on any song.</p>}
        {track && (
          <section className="mb-4">
            <h3 className="mb-1 px-2 font-bold">Now playing</h3>
            <MiniTrack track={track} onPlay={() => usePlayer.getState().toggle()} active />
          </section>
        )}
        {upNext.length > 0 && (
          <section className="mb-4">
            <div className="mb-1 flex items-center justify-between px-2">
              <h3 className="font-bold">Next in queue</h3>
              <button type="button" className="text-sm font-bold text-muted hover:text-fg hover:underline" onClick={() => send({ type: "clearUpNext" })}>
                Clear queue
              </button>
            </div>
            <QueueRows items={upNext} onPlay={(i) => send({ type: "jumpUpNext", index: i })} onRemove={(i) => send({ type: "removeUpNext", index: i })} />
          </section>
        )}
        {upcoming.length > 0 && (
          <section>
            <h3 className="mb-1 px-2 font-bold">Next up</h3>
            <QueueRows items={upcoming} onPlay={(i) => send({ type: "jumpContext", index: i })} />
          </section>
        )}
      </div>
    </>
  );
}
