import { Heart, ListMusic } from "lucide-react";
import { useState } from "react";
import { CardGrid, CardSkeletons, MediaCard, Shelf } from "@/components/cards";
import { Artwork, cx, EqualizerIcon, PlayCircle, useElementWidth } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import { ART } from "@/lib/art";
import { dominantColor } from "@/lib/artwork";
import { greeting, plural } from "@/lib/format";
import type { Route } from "@/stores/ui";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";
import { NoMusic } from "./collections";

const DAY = 86_400_000;

interface QuickItem {
  key: string;
  title: string;
  artworkId?: string | null;
  mosaic?: string[];
  icon?: React.ReactNode;
  route: Route;
  getTrackIds: () => Promise<string[]>;
}

export function HomePage() {
  const version = useLibrary((s) => s.version);
  const history = useLibrary((s) => s.historyVersion);
  const fav = useLibrary((s) => s.favoritesVersion);
  const counts = useLibrary((s) => s.counts);
  const playlists = useLibrary((s) => s.playlists);
  const navigate = useUi((s) => s.navigate);
  const [tint, setTint] = useState<string | null>(null);

  const recent = useAsync(() => api.tracks({ source: { kind: "recentlyPlayed" }, limit: 20 }), [history, version]);
  const albums = useAsync(() => api.recentlyAddedAlbums(20), [version]);
  const top = useAsync(() => api.tracks({ source: { kind: "mostPlayed" }, limit: 20 }), [history, version]);
  const mixes = useAsync(() => api.mixes(), [history, version]);
  const topArtists = useAsync(() => api.stats(Date.now() - 90 * DAY, Date.now() + DAY).then((s) => s.topArtists.map(([a]) => a)), [history, version]);
  const likedArtists = useAsync(() => api.likedArtists(), [fav, version]);
  const seed = recent.data?.[0];
  const recommended = useAsync(() => (seed ? api.related(seed.id, 12) : Promise.resolve([])), [seed?.id, version]);

  if (counts && counts.tracks === 0) {
    return (
      <div className="pt-10">
        <h1 className="px-6 text-3xl font-bold">{greeting()}</h1>
        <NoMusic />
      </div>
    );
  }

  const quick: QuickItem[] = [];
  if ((counts?.liked ?? 0) > 0)
    quick.push({
      key: "liked",
      title: "Liked Songs",
      icon: <Heart size={24} fill="currentColor" className="text-white" />,
      route: { name: "liked" },
      getTrackIds: () => api.tracks({ source: { kind: "liked" } }).then((t) => t.map((x) => x.id)),
    });
  for (const m of mixes.data ?? []) {
    if (quick.length >= 3) break;
    quick.push({ key: m.id, title: m.title, mosaic: m.artworkIds, icon: <MixArt />, route: { name: "mix", id: m.id }, getTrackIds: async () => m.trackIds });
  }
  for (const p of playlists.filter((p) => p.trackCount > 0)) {
    if (quick.length >= 6) break;
    quick.push({
      key: p.id,
      title: p.name,
      artworkId: p.artworkId,
      mosaic: p.mosaic,
      icon: <ListMusic size={22} />,
      route: { name: "playlist", id: p.id },
      getTrackIds: () => api.tracks({ source: { kind: "playlist", id: p.id } }).then((t) => t.map((x) => x.id)),
    });
  }
  for (const a of albums.data ?? []) {
    if (quick.length >= 8) break;
    quick.push({
      key: a.id,
      title: a.title,
      artworkId: a.artworkId,
      route: { name: "album", id: a.id },
      getTrackIds: () => api.tracks({ source: { kind: "album", id: a.id } }).then((t) => t.map((x) => x.id)),
    });
  }

  const favArtists = [...(topArtists.data ?? []), ...(likedArtists.data ?? [])].filter((a, i, arr) => arr.findIndex((x) => x.id === a.id) === i);
  const playTrackList = (ids: string[], i: number) => usePlayer.getState().playTracks(ids, i);

  return (
    <div className="relative pb-10">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 tint h-80"
        style={{ "--mt-tint": tint ?? "color-mix(in srgb, var(--mt-accent) 18%, transparent)", background: "linear-gradient(to bottom, var(--mt-tint), transparent)" } as React.CSSProperties}
      />
      <div className="relative px-3 pt-6">
        <h1 className="mb-5 px-3 text-3xl font-bold tracking-tight">{greeting()}</h1>

        {quick.length > 0 && (
          <QuickGrid>
            {quick.map((q) => (
              <QuickCard key={q.key} item={q} onHover={(c) => setTint(c)} />
            ))}
          </QuickGrid>
        )}

        {(recent.data?.length ?? 0) > 0 && (
          <Shelf title="Continue listening" onShowAll={() => navigate({ name: "recent" })}>
            <CardGrid rows={1}>
              {recent.data!.map((t, i) => (
                <MediaCard
                  key={t.id}
                  title={t.title}
                  subtitle={t.artistName}
                  artworkId={t.artworkId}
                  onOpen={() => (t.albumId ? navigate({ name: "album", id: t.albumId }) : navigate({ name: "artist", id: t.artistId }))}
                  onPlay={() => playTrackList(recent.data!.map((x) => x.id), i)}
                />
              ))}
            </CardGrid>
          </Shelf>
        )}

        {(mixes.data?.length ?? 0) > 0 && (
          <Shelf title="Made for you">
            <CardGrid rows={1}>
              {mixes.data!.map((m) => (
                <MediaCard key={m.id} title={m.title} subtitle={m.description} mosaic={m.artworkIds} icon={<MixArt />} onOpen={() => navigate({ name: "mix", id: m.id })} getTrackIds={async () => m.trackIds} />
              ))}
            </CardGrid>
          </Shelf>
        )}

        {albums.loading && !albums.data && <CardSkeletons />}
        {(albums.data?.length ?? 0) > 0 && (
          <Shelf title="Recently added" onShowAll={() => navigate({ name: "library", tab: "albums" })}>
            <CardGrid rows={1}>
              {albums.data!.map((a) => (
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
          </Shelf>
        )}

        {seed && (recommended.data?.length ?? 0) > 0 && (
          <Shelf title={`More like ${seed.title}`}>
            <CardGrid rows={1}>
              {recommended.data!.map((t, i) => (
                <MediaCard
                  key={t.id}
                  title={t.title}
                  subtitle={t.artistName}
                  artworkId={t.artworkId}
                  onOpen={() => (t.albumId ? navigate({ name: "album", id: t.albumId }) : navigate({ name: "artist", id: t.artistId }))}
                  onPlay={() => playTrackList(recommended.data!.map((x) => x.id), i)}
                />
              ))}
            </CardGrid>
          </Shelf>
        )}

        {(top.data?.length ?? 0) > 0 && (
          <Shelf title="Your most played" onShowAll={() => navigate({ name: "stats" })}>
            <CardGrid rows={1}>
              {top.data!.map((t, i) => (
                <MediaCard
                  key={t.id}
                  title={t.title}
                  subtitle={`${t.artistName} • ${plural(t.playCount, "play")}`}
                  artworkId={t.artworkId}
                  onOpen={() => (t.albumId ? navigate({ name: "album", id: t.albumId }) : navigate({ name: "artist", id: t.artistId }))}
                  onPlay={() => playTrackList(top.data!.map((x) => x.id), i)}
                />
              ))}
            </CardGrid>
          </Shelf>
        )}

        {favArtists.length > 0 && (
          <Shelf title="Your favorite artists">
            <CardGrid rows={1}>
              {favArtists.map((a) => (
                <MediaCard
                  key={a.id}
                  title={a.name}
                  subtitle="Artist"
                  artworkId={a.artworkId}
                  round
                  onOpen={() => navigate({ name: "artist", id: a.id })}
                  getTrackIds={() => api.tracks({ source: { kind: "artist", id: a.id } }).then((t) => t.map((x) => x.id))}
                />
              ))}
            </CardGrid>
          </Shelf>
        )}
      </div>
    </div>
  );
}

function MixArt() {
  return <img src={ART.mix} alt="" draggable={false} className="h-full w-full object-cover" />;
}

function QuickGrid({ children }: { children: React.ReactNode }) {
  const [ref, width] = useElementWidth<HTMLDivElement>();
  const cols = width >= 1100 ? 4 : width >= 560 ? 2 : 1;
  return (
    <div ref={ref} className="mb-8 grid gap-2 px-3" style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}>
      {children}
    </div>
  );
}

function QuickCard({ item, onHover }: { item: QuickItem; onHover: (c: string | null) => void }) {
  const navigate = useUi((s) => s.navigate);
  const currentId = usePlayer((s) => s.state?.current?.trackId);
  const playing = usePlayer((s) => s.state?.status === "playing");
  const [ids, setIds] = useState<string[] | null>(null);
  const active = !!currentId && !!ids?.includes(currentId);

  return (
    <div
      role="link"
      tabIndex={0}
      className="group relative flex h-16 items-center gap-3 overflow-hidden rounded bg-fg/[0.07] pr-3 transition-colors hover:bg-fg/[0.14]"
      onClick={() => navigate(item.route)}
      onKeyDown={(e) => e.key === "Enter" && navigate(item.route)}
      onMouseEnter={async () => {
        const art = item.artworkId ?? item.mosaic?.[0];
        onHover(art ? await dominantColor(art) : null);
        if (!ids) item.getTrackIds().then(setIds);
      }}
    >
      <Artwork
        id={item.artworkId}
        mosaic={item.mosaic}
        icon={item.icon}
        className={cx("h-16 w-16 shadow-lg shadow-black/40", item.key === "liked" && "!bg-gradient-to-br from-[#4b2ee0] to-[#9bd3c2]")}
        rounded="rounded-l"
      />
      <span className="min-w-0 flex-1 truncate font-bold group-hover:pr-10" title={item.title}>
        {item.title}
      </span>
      {active && <span className="group-hover:hidden"><EqualizerIcon playing={playing} /></span>}
      <div className="absolute right-3 top-1/2 -translate-y-1/2 opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
        <PlayCircle
          size={36}
          playing={active && playing}
          onClick={async () => {
            if (active) return usePlayer.getState().toggle();
            const list = ids ?? (await item.getTrackIds());
            usePlayer.getState().playTracks(list, 0);
          }}
        />
      </div>
    </div>
  );
}
