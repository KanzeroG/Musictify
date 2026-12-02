import { BarChart3 } from "lucide-react";
import { useState } from "react";
import { Artwork, cx, EmptyState, Skeleton } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api } from "@/lib/api";
import { formatLongDuration, plural } from "@/lib/format";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";

const DAY = 86_400_000;
const RANGES = {
  week: { label: "Last 7 days", days: 7 },
  month: { label: "Last 30 days", days: 30 },
  year: { label: "Last 12 months", days: 365 },
  all: { label: "All time", days: 0 },
} as const;
type RangeKey = keyof typeof RANGES;

export function StatsPage() {
  const [range, setRange] = useState<RangeKey>("month");
  const history = useLibrary((s) => s.historyVersion);
  const navigate = useUi((s) => s.navigate);
  const days = RANGES[range].days;
  // Day-aligned bounds keep the query stable between renders.
  const to = Math.ceil(Date.now() / DAY) * DAY;
  const from = days ? to - days * DAY : 0;
  const { data, loading } = useAsync(() => api.stats(from, to), [from, to, history]);

  return (
    <div className="px-6 pb-10 pt-8">
      <h1 className="text-4xl font-black tracking-tight">Listening stats</h1>
      <p className="mt-2 text-sm text-muted">Computed on this device from your own listening history. Plays count after 30 seconds.</p>
      <div className="my-6 flex gap-2" role="tablist">
        {(Object.keys(RANGES) as RangeKey[]).map((k) => (
          <button
            key={k}
            type="button"
            role="tab"
            aria-selected={range === k}
            onClick={() => setRange(k)}
            className={cx("h-8 rounded-full px-3 text-sm transition-colors", range === k ? "bg-fg text-canvas" : "bg-surface-2 text-fg hover:bg-hover")}
          >
            {RANGES[k].label}
          </button>
        ))}
      </div>

      {loading && !data && <Skeleton className="h-40 w-full" />}
      {data && data.plays === 0 && <EmptyState icon={<BarChart3 size={48} />} title="No listening history in this period" description="Play some music and come back later." />}
      {data && data.plays > 0 && (
        <>
          <div className="mb-8 grid grid-cols-3 gap-3">
            <Stat label="Listening time" value={formatLongDuration(data.totalListenedMs)} />
            <Stat label="Plays" value={data.plays.toLocaleString()} />
            <Stat label="Different songs" value={data.distinctTracks.toLocaleString()} />
          </div>

          {data.perDay.length > 1 && <DayChart perDay={data.perDay} />}

          <div className="grid gap-8 xl:grid-cols-2">
            <section>
              <h2 className="mb-3 text-2xl font-bold">Top songs</h2>
              <ol>
                {data.topTracks.map(([t, n], i) => (
                  <li key={t.id}>
                    <button
                      type="button"
                      onDoubleClick={() => usePlayer.getState().playTracks(data.topTracks.map(([x]) => x.id), i)}
                      onClick={() => t.albumId && navigate({ name: "album", id: t.albumId })}
                      className="flex w-full items-center gap-3 rounded-md p-2 text-left hover:bg-hover"
                    >
                      <span className="w-6 text-right tabular text-muted">{i + 1}</span>
                      <Artwork id={t.artworkId} className="h-10 w-10" />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate">{t.title}</span>
                        <span className="block truncate text-sm text-muted">{t.artistName}</span>
                      </span>
                      <span className="text-sm tabular text-muted">{plural(n, "play")}</span>
                    </button>
                  </li>
                ))}
              </ol>
            </section>
            <section>
              <h2 className="mb-3 text-2xl font-bold">Top artists</h2>
              <ol>
                {data.topArtists.map(([a, n], i) => (
                  <li key={a.id}>
                    <button type="button" onClick={() => navigate({ name: "artist", id: a.id })} className="flex w-full items-center gap-3 rounded-md p-2 text-left hover:bg-hover">
                      <span className="w-6 text-right tabular text-muted">{i + 1}</span>
                      <Artwork id={a.artworkId} className="h-10 w-10" rounded="rounded-full" />
                      <span className="flex-1 truncate">{a.name}</span>
                      <span className="text-sm tabular text-muted">{plural(n, "play")}</span>
                    </button>
                  </li>
                ))}
              </ol>
              {data.topGenres.length > 0 && (
                <>
                  <h2 className="mb-3 mt-8 text-2xl font-bold">Top genres</h2>
                  <div className="flex flex-wrap gap-2">
                    {data.topGenres.map(([g, n]) => (
                      <span key={g} className="rounded-full bg-surface-2 px-3 py-1.5 text-sm">
                        {g} <span className="text-muted">· {n}</span>
                      </span>
                    ))}
                  </div>
                </>
              )}
            </section>
          </div>
        </>
      )}
    </div>
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg bg-surface-2 p-5">
      <div className="text-sm text-muted">{label}</div>
      <div className="mt-1 text-3xl font-bold tabular">{value}</div>
    </div>
  );
}

function DayChart({ perDay }: { perDay: [number, number][] }) {
  const max = Math.max(...perDay.map(([, ms]) => ms));
  return (
    <section className="mb-8">
      <h2 className="mb-3 text-2xl font-bold">Minutes per day</h2>
      <div className="flex h-32 items-end gap-1 rounded-lg bg-surface-2 p-4" role="img" aria-label="Listening minutes per day">
        {perDay.map(([day, ms]) => (
          <div
            key={day}
            title={`${new Date(day).toLocaleDateString()}: ${Math.round(ms / 60000)} min`}
            className="min-w-[3px] flex-1 rounded-t-sm bg-accent/80 hover:bg-accent"
            style={{ height: `${Math.max(3, (ms / max) * 100)}%` }}
          />
        ))}
      </div>
    </section>
  );
}
