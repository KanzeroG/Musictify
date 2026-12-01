import { Search as SearchIcon } from "lucide-react";
import { useEffect, useState } from "react";
import { CardGrid, MediaCard, Shelf } from "@/components/cards";
import { TrackList } from "@/components/TrackList";
import { Artwork, cx, EmptyState, PlayCircle } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import type { SearchResults } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";

type Tab = "all" | "songs" | "albums" | "artists" | "playlists";

function useDebounced<T>(value: T, ms: number) {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setV(value), ms);
    return () => window.clearTimeout(id);
  }, [value, ms]);
  return v;
}

export function SearchPage({ query }: { query: string }) {
  const q = useDebounced(query.trim(), 150);
  const version = useLibrary((s) => s.version);
  const fav = useLibrary((s) => s.favoritesVersion);
  const [tab, setTab] = useState<Tab>("all");
  const results = useAsync<SearchResults | null>(() => (q ? api.search(q, tab === "all" ? 20 : 100) : Promise.resolve(null)), [q, tab, version, fav]);
  const navigate = useUi((s) => s.navigate);
  const counts = useLibrary((s) => s.counts);

  if (!q) {
    return (
      <EmptyState
        icon={<SearchIcon size={48} />}
        title="Search your music"
        description={`Find songs, albums, artists and playlists across ${counts ? `${counts.tracks.toLocaleString()} songs` : "your library"}. Online music providers are not available yet.`}
      />
    );
  }

  const r = results.data;
  const empty = r && !r.tracks.length && !r.albums.length && !r.artists.length && !r.playlists.length;

  return (
    <div className="px-3 pb-10 pt-4">
      <div className="mb-6 flex gap-2 px-3" role="tablist">
        {(["all", "songs", "albums", "artists", "playlists"] as const).map((t) => (
          <button
            key={t}
            type="button"
            role="tab"
            aria-selected={tab === t}
            onClick={() => setTab(t)}
            className={cx("h-8 rounded-full px-3 text-sm capitalize transition-colors", tab === t ? "bg-fg text-canvas" : "bg-surface-2 text-fg hover:bg-hover")}
          >
            {t}
          </button>
        ))}
      </div>

      {empty && <EmptyState title={`No results found for “${q}”`} description="Check the spelling, or try fewer or different keywords." />}

      {r && !empty && (
        <>
          {tab === "all" && r.tracks.length > 0 && (
            <div className="mb-8 grid gap-6 px-3 xl:grid-cols-[minmax(320px,2fr)_3fr]">
              <section>
                <h2 className="mb-2 text-2xl font-bold">Top result</h2>
                <TopResult r={r} />
              </section>
              <section className="min-w-0">
                <h2 className="mb-2 text-2xl font-bold">Songs</h2>
                <TrackList tracks={r.tracks.slice(0, 4)} showAlbum={false} />
              </section>
            </div>
          )}
          {tab === "songs" && r.tracks.length > 0 && (
            <div className="px-3">
              <TrackList tracks={r.tracks} />
            </div>
          )}
          {(tab === "all" || tab === "artists") && r.artists.length > 0 && (
            <Shelf title="Artists">
              <CardGrid rows={tab === "all" ? 1 : undefined}>
                {r.artists.map((a) => (
                  <MediaCard key={a.id} title={a.name} subtitle="Artist" artworkId={a.artworkId} round onOpen={() => navigate({ name: "artist", id: a.id })} getTrackIds={() => api.tracks({ source: { kind: "artist", id: a.id } }).then((t) => t.map((x) => x.id))} />
                ))}
              </CardGrid>
            </Shelf>
          )}
          {(tab === "all" || tab === "albums") && r.albums.length > 0 && (
            <Shelf title="Albums">
              <CardGrid rows={tab === "all" ? 1 : undefined}>
                {r.albums.map((a) => (
                  <MediaCard key={a.id} title={a.title} subtitle={`${a.year ? `${a.year} • ` : ""}${a.artistName}`} artworkId={a.artworkId} onOpen={() => navigate({ name: "album", id: a.id })} getTrackIds={() => api.tracks({ source: { kind: "album", id: a.id } }).then((t) => t.map((x) => x.id))} />
                ))}
              </CardGrid>
            </Shelf>
          )}
          {(tab === "all" || tab === "playlists") && r.playlists.length > 0 && (
            <Shelf title="Playlists">
              <CardGrid rows={tab === "all" ? 1 : undefined}>
                {r.playlists.map((p) => (
                  <MediaCard key={p.id} title={p.name} subtitle={`${p.trackCount} songs`} artworkId={p.artworkId} mosaic={p.mosaic} onOpen={() => navigate({ name: "playlist", id: p.id })} getTrackIds={() => api.tracks({ source: { kind: "playlist", id: p.id } }).then((t) => t.map((x) => x.id))} />
                ))}
              </CardGrid>
            </Shelf>
          )}
        </>
      )}
    </div>
  );
}

function TopResult({ r }: { r: SearchResults }) {
  const navigate = useUi((s) => s.navigate);
  const t = r.tracks[0];
  const artist = r.artists[0];
  // Prefer an exact artist match as the top result, otherwise the best song.
  const showArtist = artist && artist.name.toLowerCase() === t.artistName.toLowerCase() && r.tracks.filter((x) => x.artistId === artist.id).length > 1;
  return (
    <div
      role="link"
      tabIndex={0}
      onClick={() => (showArtist ? navigate({ name: "artist", id: artist.id }) : t.albumId && navigate({ name: "album", id: t.albumId }))}
      className="group relative rounded-lg bg-surface-2 p-5 transition-colors hover:bg-hover"
    >
      <Artwork id={showArtist ? artist.artworkId : t.artworkId} className="mb-5 h-24 w-24 shadow-lg shadow-black/40" rounded={showArtist ? "rounded-full" : "rounded-md"} />
      <div className="truncate text-3xl font-bold">{showArtist ? artist.name : t.title}</div>
      <div className="mt-1 text-sm text-muted">
        {showArtist ? (
          "Artist"
        ) : (
          <>
            Song • <span className="text-fg">{t.artistName}</span>
          </>
        )}
      </div>
      <div className="absolute bottom-5 right-5 translate-y-2 opacity-0 transition-all group-hover:translate-y-0 group-hover:opacity-100">
        <PlayCircle
          onClick={async () => {
            if (showArtist) {
              const tracks = await api.tracks({ source: { kind: "artist", id: artist.id } });
              usePlayer.getState().playTracks(tracks.map((x) => x.id), 0);
            } else usePlayer.getState().playTracks(r.tracks.map((x) => x.id), 0);
          }}
        />
      </div>
    </div>
  );
}
