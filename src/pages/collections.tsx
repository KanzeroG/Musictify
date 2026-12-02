import { open } from "@tauri-apps/plugin-dialog";
import { ArrowDownCircle, Clock3, Heart, ListMusic, MoreHorizontal, Shuffle } from "lucide-react";
import { useState, type ReactNode } from "react";
import { ActionBar, CollectionHeader } from "@/components/cards";
import { TrackList, type TrackListProps } from "@/components/TrackList";
import { useDialogs } from "@/components/overlays";
import { LikeIcon } from "@/components/motion";
import { Button, EmptyState, IconButton, PlayCircle, Skeleton } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { playlistMenu } from "@/layouts/Sidebar";
import { api, errorMessage } from "@/lib/api";
import { ART } from "@/lib/art";
import { displayPath, formatLongDuration, plural } from "@/lib/format";
import type { SortField, Track, TrackSource } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { toast, useUi } from "@/stores/ui";

function Dot() {
  return <span aria-hidden>•</span>;
}

function summary(tracks: Track[]) {
  const ms = tracks.reduce((a, t) => a + t.durationMs, 0);
  return `${plural(tracks.length, "song")}, ${formatLongDuration(ms)}`;
}

/** Play/pause state for a list: true when the current track belongs to `ids`. */
function usePlayingFrom(ids: string[]) {
  const current = usePlayer((s) => s.state?.current?.trackId);
  const playing = usePlayer((s) => s.state?.status === "playing");
  return { isCurrent: !!current && ids.includes(current), playing };
}

function PlayControls({ tracks, extra }: { tracks: Track[]; extra?: ReactNode }) {
  const ids = tracks.filter((t) => t.playable).map((t) => t.id);
  const { isCurrent, playing } = usePlayingFrom(ids);
  const shuffleOn = usePlayer((s) => s.state?.shuffle ?? false);
  return (
    <ActionBar>
      <PlayCircle
        size={56}
        playing={isCurrent && playing}
        onClick={() => (isCurrent ? usePlayer.getState().toggle() : usePlayer.getState().playTracks(ids, 0))}
      />
      <IconButton
        label="Shuffle play"
        size="lg"
        active={isCurrent && shuffleOn}
        disabled={ids.length === 0}
        onClick={() => usePlayer.getState().playTracks(ids, Math.floor(Math.random() * ids.length), { shuffle: true })}
      >
        <Shuffle size={26} />
      </IconButton>
      {extra}
    </ActionBar>
  );
}

function ListSkeleton() {
  return (
    <div className="space-y-2 px-6 pt-6">
      {Array.from({ length: 8 }, (_, i) => (
        <div key={i} className="flex items-center gap-3">
          <Skeleton className="h-10 w-10" />
          <div className="flex-1 space-y-1.5">
            <Skeleton className="h-3.5 w-1/3" />
            <Skeleton className="h-3 w-1/5" />
          </div>
        </div>
      ))}
    </div>
  );
}

/** Track list with user-selectable sort (persisted per page while the app runs). */
function useSortedTracks(source: TrackSource, deps: unknown[]) {
  const [sort, setSort] = useState<{ field: SortField; descending: boolean }>({ field: "default", descending: false });
  const state = useAsync(() => api.tracks({ source, sort: sort.field, descending: sort.descending }), [JSON.stringify(source), sort, ...deps]);
  const onChange = (field: SortField) =>
    setSort((s) => (s.field !== field ? { field, descending: false } : s.descending ? { field: "default", descending: false } : { field, descending: true }));
  return { ...state, sort: { ...sort, onChange } as TrackListProps["sort"] };
}

// ---- Liked Songs ---------------------------------------------------------------------------

export function LikedPage() {
  const fav = useLibrary((s) => s.favoritesVersion);
  const version = useLibrary((s) => s.version);
  const { data, loading, sort } = useSortedTracks({ kind: "liked" }, [fav, version]);
  return (
    <>
      <CollectionHeader
        type="Playlist"
        title="Liked Songs"
        icon={<Heart size={72} fill="currentColor" className="text-white" />}
        meta={<span>{data ? plural(data.length, "song") : ""}</span>}
      />
      {loading && !data ? <ListSkeleton /> : null}
      {data && data.length === 0 && (
        <EmptyState art={ART.liked} title="Songs you like will appear here" description="Save songs by tapping the heart icon." />
      )}
      {data && data.length > 0 && (
        <>
          <PlayControls tracks={data} />
          <div className="px-6 pb-8">
            <TrackList tracks={data} showDateAdded sort={sort} />
          </div>
        </>
      )}
    </>
  );
}

// ---- Recently played -----------------------------------------------------------------------

export function RecentPage() {
  const history = useLibrary((s) => s.historyVersion);
  const { data, loading } = useAsync(() => api.tracks({ source: { kind: "recentlyPlayed" }, limit: 200 }), [history]);
  return (
    <>
      <CollectionHeader type="History" title="Recently Played" icon={<Clock3 size={72} />} meta={<span>{data ? plural(data.length, "song") : ""}</span>} />
      {loading && !data && <ListSkeleton />}
      {data?.length === 0 && <EmptyState icon={<Clock3 size={48} />} title="Nothing played yet" description="Songs you listen to for at least 30 seconds show up here." />}
      {data && data.length > 0 && (
        <>
          <PlayControls tracks={data} />
          <div className="px-6 pb-8">
            <TrackList tracks={data} />
          </div>
        </>
      )}
    </>
  );
}

// ---- All songs -----------------------------------------------------------------------------

export function AllSongsList() {
  const version = useLibrary((s) => s.version);
  const fav = useLibrary((s) => s.favoritesVersion);
  const { data, loading, sort } = useSortedTracks({ kind: "all" }, [version, fav]);
  if (loading && !data) return <ListSkeleton />;
  if (!data?.length) return <NoMusic />;
  return (
    <>
      <PlayControls tracks={data} />
      <div className="px-6 pb-8">
        <TrackList tracks={data} showDateAdded sort={sort} />
      </div>
    </>
  );
}

export function NoMusic() {
  const navigate = useUi((s) => s.navigate);
  return (
    <EmptyState
      art={ART.library}
      title="Your library is empty"
      description="Add a folder with your music, or drag and drop files and folders anywhere onto this window. Musictify reads your files in place — nothing is uploaded or copied."
      action={
        <div className="flex gap-2">
          <Button variant="primary" onClick={addMusicFolder}>
            Add music folder
          </Button>
          <Button onClick={() => navigate({ name: "settings", section: "library" })}>Library settings</Button>
        </div>
      }
    />
  );
}

export async function addMusicFolder() {
  const path = await open({ directory: true, multiple: false, title: "Choose a music folder" });
  if (typeof path !== "string") return;
  try {
    const f = await api.addFolder(path);
    toast(`Scanning ${displayPath(f.path)}…`);
  } catch (e) {
    toast(errorMessage(e), "error");
  }
}

// ---- Album ---------------------------------------------------------------------------------

export function AlbumPage({ id }: { id: string }) {
  const version = useLibrary((s) => s.version);
  const fav = useLibrary((s) => s.favoritesVersion);
  const navigate = useUi((s) => s.navigate);
  const album = useAsync(() => api.album(id), [id, version, fav]);
  const tracks = useAsync(() => api.tracks({ source: { kind: "album", id } }), [id, version, fav]);

  if (album.error) return <EmptyState title="Album not found" description="It may have been removed from your library." />;
  const a = album.data;
  return (
    <>
      <CollectionHeader
        type="Album"
        title={a?.title ?? ""}
        artworkId={a?.artworkId}
        meta={
          a && (
            <>
              <button type="button" className="font-bold hover:underline" onClick={() => navigate({ name: "artist", id: a.artistId })}>
                {a.artistName}
              </button>
              {a.year && (
                <>
                  <Dot />
                  <span>{a.year}</span>
                </>
              )}
              <Dot />
              <span className="text-white/70">{tracks.data ? summary(tracks.data) : ""}</span>
            </>
          )
        }
      />
      {tracks.data && (
        <>
          <PlayControls
            tracks={tracks.data}
            extra={
              a && (
                <>
                  <IconButton
                    label={a.liked ? "Remove from Your Library" : "Save to Your Library"}
                    size="lg"
                    className={a.liked ? "!text-accent" : ""}
                    onClick={async () => {
                      await api.setFavorite("album", a.id, !a.liked);
                      album.reload();
                      useLibrary.setState((s) => ({ favoritesVersion: s.favoritesVersion + 1 }));
                    }}
                  >
                    <LikeIcon liked={a.liked} size={28} />
                  </IconButton>
                </>
              )
            }
          />
          <div className="px-6 pb-8">
            <TrackList tracks={tracks.data} showAlbum={false} showArtwork={false} numbering="trackNo" />
          </div>
        </>
      )}
      {tracks.loading && !tracks.data && <ListSkeleton />}
    </>
  );
}

// ---- Playlist ------------------------------------------------------------------------------

export function PlaylistPage({ id }: { id: string }) {
  const pv = useLibrary((s) => s.playlistsVersion);
  const version = useLibrary((s) => s.version);
  const fav = useLibrary((s) => s.favoritesVersion);
  const folders = useLibrary((s) => s.playlistFolders);
  const playlist = useAsync(() => api.playlist(id), [id, pv, version]);
  const tracks = useAsync(() => api.tracks({ source: { kind: "playlist", id } }), [id, pv, version, fav]);
  const p = playlist.data;

  if (playlist.error) return <EmptyState title="Playlist not found" description="It may have been deleted." />;

  const changeArtwork = async () => {
    if (!p) return;
    const path = await open({ multiple: false, filters: [{ name: "Image", extensions: ["png", "jpg", "jpeg", "webp"] }] });
    if (typeof path !== "string") return;
    try {
      await api.setPlaylistArtwork(p.id, path);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  return (
    <>
      <CollectionHeader
        type="Playlist"
        title={p?.name ?? ""}
        artworkId={p?.artworkId}
        mosaic={p?.mosaic}
        icon={<ListMusic size={72} />}
        description={p?.description || undefined}
        onArtworkClick={changeArtwork}
        meta={p && <span className="text-white/80">{tracks.data ? summary(tracks.data) : ""}</span>}
      />
      {tracks.data && p && (
        <>
          <PlayControls
            tracks={tracks.data}
            extra={
              <IconButton label="More options" size="lg" onClick={(e) => useUi.getState().openMenu({ x: e.clientX, y: e.clientY, items: playlistMenu(p, folders) })}>
                <MoreHorizontal size={28} />
              </IconButton>
            }
          />
          {tracks.data.length === 0 ? (
            <EmptyState
              art={ART.playlist}
              title="This playlist is empty"
              description="Right-click any song and choose “Add to playlist”, or drag songs onto this playlist in the sidebar."
            />
          ) : (
            <div className="px-6 pb-8">
              <TrackList
                tracks={tracks.data}
                showDateAdded
                playlistId={p.id}
                onReorder={async (positions, to) => {
                  try {
                    await api.moveInPlaylist(p.id, positions, to);
                  } catch (e) {
                    toast(errorMessage(e), "error");
                  }
                }}
              />
            </div>
          )}
        </>
      )}
      {tracks.loading && !tracks.data && <ListSkeleton />}
    </>
  );
}

// ---- Mix -----------------------------------------------------------------------------------

export function MixPage({ id }: { id: string }) {
  const mixes = useAsync(() => api.mixes(), [id]);
  const mix = mixes.data?.find((m) => m.id === id);
  const tracks = useAsync(() => (mix ? api.tracksByIds(mix.trackIds) : Promise.resolve([] as Track[])), [mix?.id, mix?.trackIds.length]);
  if (mixes.data && !mix) return <EmptyState title="This mix is no longer available" description="Mixes are rebuilt daily from your listening history." />;
  return (
    <>
      <CollectionHeader
        type="Mix · made from your listening"
        title={mix?.title ?? ""}
        mosaic={mix?.artworkIds}
        icon={<img src={ART.mix} alt="" draggable={false} className="h-full w-full object-cover" />}
        description={mix?.description}
        meta={<span className="text-white/80">{tracks.data ? summary(tracks.data) : ""}</span>}
      />
      {tracks.data && tracks.data.length > 0 && (
        <>
          <PlayControls
            tracks={tracks.data}
            extra={
              <Button onClick={() => useDialogs.getState().open({ kind: "createPlaylist", trackIds: tracks.data!.map((t) => t.id) })}>Save as playlist</Button>
            }
          />
          <div className="px-6 pb-8">
            <TrackList tracks={tracks.data} />
          </div>
        </>
      )}
    </>
  );
}

// ---- Downloads -----------------------------------------------------------------------------

export function DownloadsPage() {
  const version = useLibrary((s) => s.version);
  const { data, loading } = useAsync(() => api.tracks({ source: { kind: "downloaded" } }), [version]);
  return (
    <>
      <CollectionHeader type="Offline" title="Downloads" icon={<ArrowDownCircle size={72} />} meta={<span>{data ? summary(data) : ""}</span>} />
      {loading && !data && <ListSkeleton />}
      {data?.length === 0 && (
        <EmptyState art={ART.downloads} title="No downloads yet" description="Right-click a cloud song and choose “Download for offline” to keep it on this PC." />
      )}
      {data && data.length > 0 && (
        <>
          <PlayControls tracks={data} />
          <div className="px-6 pb-8">
            <TrackList tracks={data} />
          </div>
        </>
      )}
    </>
  );
}
