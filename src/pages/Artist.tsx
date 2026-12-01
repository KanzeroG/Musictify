import { UserRound } from "lucide-react";
import { useState } from "react";
import { ActionBar, CardGrid, CollectionHeader, MediaCard, Shelf } from "@/components/cards";
import { TrackList } from "@/components/TrackList";
import { LikeIcon } from "@/components/motion";
import { Button, EmptyState, IconButton, PlayCircle } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import { plural } from "@/lib/format";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";

export function ArtistPage({ id }: { id: string }) {
  const version = useLibrary((s) => s.version);
  const fav = useLibrary((s) => s.favoritesVersion);
  const navigate = useUi((s) => s.navigate);
  const artist = useAsync(() => api.artist(id), [id, version, fav]);
  const tracks = useAsync(() => api.tracks({ source: { kind: "artist", id } }), [id, version, fav]);
  const albums = useAsync(() => api.artistAlbums(id), [id, version]);
  const [expanded, setExpanded] = useState(false);
  const current = usePlayer((s) => s.state?.current?.trackId);
  const playing = usePlayer((s) => s.state?.status === "playing");

  if (artist.error) return <EmptyState title="Artist not found" />;
  const a = artist.data;
  const ids = (tracks.data ?? []).filter((t) => t.playable).map((t) => t.id);
  const isCurrent = !!current && ids.includes(current);
  const totalPlays = (tracks.data ?? []).reduce((s, t) => s + t.playCount, 0);

  return (
    <>
      <CollectionHeader
        type="Artist"
        title={a?.name ?? ""}
        artworkId={a?.artworkId}
        round
        icon={<UserRound size={72} />}
        meta={a && <span>{`${plural(a.trackCount, "song")} in your library${totalPlays ? ` · ${plural(totalPlays, "play")}` : ""}`}</span>}
      />
      <ActionBar>
        <PlayCircle size={56} playing={isCurrent && playing} onClick={() => (isCurrent ? usePlayer.getState().toggle() : usePlayer.getState().playTracks(ids, 0))} />
        {a && (
          <IconButton
            label={a.liked ? "Unfollow" : "Follow"}
            size="lg"
            className={a.liked ? "!text-accent" : ""}
            onClick={async () => {
              await api.setFavorite("artist", a.id, !a.liked);
              useLibrary.setState((s) => ({ favoritesVersion: s.favoritesVersion + 1 }));
            }}
          >
            <LikeIcon liked={a.liked} size={28} />
          </IconButton>
        )}
      </ActionBar>
      {tracks.data && tracks.data.length > 0 && (
        <section className="px-6 pb-6">
          <h2 className="mb-2 text-2xl font-bold">Popular in your library</h2>
          <TrackList tracks={expanded ? tracks.data : tracks.data.slice(0, 5)} />
          {tracks.data.length > 5 && (
            <Button variant="ghost" className="mt-2" onClick={() => setExpanded((e) => !e)}>
              {expanded ? "Show less" : `See all ${tracks.data.length} songs`}
            </Button>
          )}
        </section>
      )}
      {albums.data && albums.data.length > 0 && (
        <div className="px-3 pb-10">
          <Shelf title="Discography">
            <CardGrid>
              {albums.data.map((al) => (
                <MediaCard
                  key={al.id}
                  title={al.title}
                  subtitle={`${al.year ?? "Album"} • ${plural(al.trackCount, "song")}`}
                  artworkId={al.artworkId}
                  onOpen={() => navigate({ name: "album", id: al.id })}
                  getTrackIds={() => api.tracks({ source: { kind: "album", id: al.id } }).then((t) => t.map((x) => x.id))}
                />
              ))}
            </CardGrid>
          </Shelf>
        </div>
      )}
    </>
  );
}
