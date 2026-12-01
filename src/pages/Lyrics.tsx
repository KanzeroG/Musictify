import { open } from "@tauri-apps/plugin-dialog";
import { MicVocal } from "lucide-react";
import { useArtworkColor } from "@/components/cards";
import { Button, EmptyState, Skeleton } from "@/components/ui";
import { LyricsView, useLyrics } from "@/features/lyrics";
import { api, errorMessage } from "@/lib/api";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { toast } from "@/stores/ui";

export function LyricsPage() {
  const track = usePlayer((s) => s.currentTrack);
  const lyrics = useLyrics(track?.id);
  const color = useArtworkColor(track?.artworkId, "#3b4a5a");

  if (!track) return <EmptyState icon={<MicVocal size={48} />} title="Nothing playing" description="Start a song to see its lyrics." />;

  const importLyrics = async () => {
    const path = await open({ multiple: false, filters: [{ name: "Lyrics", extensions: ["lrc", "txt"] }] });
    if (typeof path !== "string") return;
    try {
      await api.importLyrics(track.id, path);
      useLibrary.setState((s) => ({ version: s.version + 1 }));
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  return (
    <div className="min-h-full px-10 py-12 transition-[background] duration-700 lg:px-24" style={{ background: color }}>
      {lyrics.loading && !lyrics.data && (
        <div className="space-y-4">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-8 w-2/3 !bg-white/10" />
          ))}
        </div>
      )}
      {lyrics.data && (
        <div className="max-w-3xl">
          <LyricsView lyrics={lyrics.data} />
          <p className="mt-12 text-xs text-white/60">
            Lyrics source: {lyrics.data.source === "sidecar" ? "LRC file next to the song" : lyrics.data.source === "embedded" ? "embedded in the audio file" : "imported by you"}
          </p>
        </div>
      )}
      {!lyrics.loading && !lyrics.data && (
        <div className="mx-auto max-w-md pt-16 text-center text-white">
          <MicVocal size={48} className="mx-auto mb-4 opacity-80" />
          <h2 className="text-2xl font-bold">No lyrics for “{track.title}”</h2>
          <p className="mt-2 text-sm text-white/75">
            Musictify shows lyrics from a <code>.lrc</code> file next to the song, lyrics embedded in the file, or a file you import. Online lyrics providers aren't available yet.
          </p>
          <Button variant="secondary" className="mt-6 !border-white/60 !text-white hover:!border-white" onClick={importLyrics}>
            Import lyrics file…
          </Button>
        </div>
      )}
    </div>
  );
}
