import { FolderPlus, ListMusic, Plus } from "lucide-react";
import { CardGrid, CardSkeletons, MediaCard } from "@/components/cards";
import { useDialogs } from "@/components/overlays";
import { Button, cx, EmptyState } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { importM3u, playlistMenu } from "@/layouts/Sidebar";
import { api } from "@/lib/api";
import { ART } from "@/lib/art";
import { formatBytes, formatLongDuration, plural } from "@/lib/format";
import { useLibrary } from "@/stores/library";
import { useUi, type LibraryTab } from "@/stores/ui";
import { AllSongsList } from "./collections";

export function LibraryPage({ tab = "songs" }: { tab?: LibraryTab }) {
  const navigate = useUi((s) => s.navigate);
  const counts = useLibrary((s) => s.counts);
  return (
    <div className="pb-10">
      <header className="px-6 pb-2 pt-8">
        <h1 className="text-4xl font-black tracking-tight">Your Library</h1>
        {counts && (
          <p className="mt-2 text-sm text-muted">
            {plural(counts.tracks, "song")} · {plural(counts.albums, "album")} · {plural(counts.artists, "artist")} · {formatLongDuration(counts.totalDurationMs)} ·{" "}
            {formatBytes(counts.totalBytes)}
          </p>
        )}
      </header>
      <div className="sticky top-0 z-10 flex gap-2 bg-surface px-6 py-3" role="tablist">
        {(["songs", "albums", "artists", "playlists"] as const).map((t) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={tab === t}
            onClick={() => navigate({ name: "library", tab: t }, { replace: true })}
            className={cx("h-8 rounded-full px-3 text-sm capitalize transition-colors", tab === t ? "bg-fg text-canvas" : "bg-surface-2 text-fg hover:bg-hover")}
          >
            {t}
          </button>
        ))}
      </div>
      {tab === "songs" && <AllSongsList />}
      {tab === "albums" && <AlbumsGrid />}
      {tab === "artists" && <ArtistsGrid />}
      {tab === "playlists" && <PlaylistsGrid />}
    </div>
  );
}

function AlbumsGrid() {
  const version = useLibrary((s) => s.version);
  const navigate = useUi((s) => s.navigate);
  const { data } = useAsync(() => api.albums(), [version]);
  if (!data) return <CardSkeletons />;
  if (!data.length) return <EmptyState title="No albums yet" description="Albums appear once your music files have album tags." />;
  return (
    <div className="px-3">
      <CardGrid>
        {data.map((a) => (
          <MediaCard
            key={a.id}
            title={a.title}
            subtitle={`${a.year ? `${a.year} • ` : ""}${a.artistName}`}
            artworkId={a.artworkId}
            onOpen={() => navigate({ name: "album", id: a.id })}
            getTrackIds={() => api.tracks({ source: { kind: "album", id: a.id } }).then((t) => t.map((x) => x.id))}
          />
        ))}
      </CardGrid>
    </div>
  );
}

function ArtistsGrid() {
  const version = useLibrary((s) => s.version);
  const navigate = useUi((s) => s.navigate);
  const { data } = useAsync(() => api.artists(), [version]);
  if (!data) return <CardSkeletons />;
  if (!data.length) return <EmptyState title="No artists yet" />;
  return (
    <div className="px-3">
      <CardGrid>
        {data.map((a) => (
          <MediaCard
            key={a.id}
            title={a.name}
            subtitle={plural(a.trackCount, "song")}
            artworkId={a.artworkId}
            round
            onOpen={() => navigate({ name: "artist", id: a.id })}
            getTrackIds={() => api.tracks({ source: { kind: "artist", id: a.id } }).then((t) => t.map((x) => x.id))}
          />
        ))}
      </CardGrid>
    </div>
  );
}

function PlaylistsGrid() {
  const playlists = useLibrary((s) => s.playlists);
  const folders = useLibrary((s) => s.playlistFolders);
  const navigate = useUi((s) => s.navigate);
  const dialogs = useDialogs();
  return (
    <div className="px-3">
      <div className="mb-4 flex gap-2 px-3">
        <Button variant="primary" onClick={() => dialogs.open({ kind: "createPlaylist" })}>
          <Plus size={16} /> New playlist
        </Button>
        <Button onClick={() => dialogs.open({ kind: "createFolder" })}>
          <FolderPlus size={16} /> New folder
        </Button>
        <Button variant="ghost" onClick={importM3u}>
          Import M3U…
        </Button>
      </div>
      {playlists.length === 0 ? (
        <EmptyState art={ART.playlist} title="Create your first playlist" description="It's easy — we'll help you." />
      ) : (
        <CardGrid>
          {playlists.map((p) => (
            <MediaCard
              key={p.id}
              title={p.name}
              subtitle={`${plural(p.trackCount, "song")}${p.folderId ? ` • ${folders.find((f) => f.id === p.folderId)?.name ?? ""}` : ""}`}
              artworkId={p.artworkId}
              mosaic={p.mosaic}
              icon={<ListMusic size={40} />}
              onOpen={() => navigate({ name: "playlist", id: p.id })}
              getTrackIds={() => api.tracks({ source: { kind: "playlist", id: p.id } }).then((t) => t.map((x) => x.id))}
              onContextMenu={(e) => {
                e.preventDefault();
                useUi.getState().openMenu({ x: e.clientX, y: e.clientY, items: playlistMenu(p, folders) });
              }}
            />
          ))}
        </CardGrid>
      )}
    </div>
  );
}
