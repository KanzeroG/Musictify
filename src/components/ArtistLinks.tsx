import type { Track } from "@/lib/types";
import { useUi } from "@/stores/ui";

/** Credited artists, each linking to its own page. */
export function ArtistLinks({ track }: { track: Pick<Track, "artists"> }) {
  const navigate = useUi((s) => s.navigate);
  return track.artists.map((a, i) => (
    <span key={a.id}>
      {i > 0 && ", "}
      <button
        type="button"
        className="hover:text-fg hover:underline"
        onClick={(e) => {
          e.stopPropagation();
          navigate({ name: "artist", id: a.id });
        }}
      >
        {a.name}
      </button>
    </span>
  ));
}
