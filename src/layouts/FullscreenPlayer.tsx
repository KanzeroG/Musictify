import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minimize2, Repeat, Repeat1, Shuffle, SkipBack, SkipForward } from "lucide-react";
import { useEffect } from "react";
import { useArtworkColor } from "@/components/cards";
import { CoverArt, PlayPauseGlyph, usePresence } from "@/components/motion";
import { cx, IconButton } from "@/components/ui";
import { LyricsView, useLyrics } from "@/features/lyrics";
import { usePlayer } from "@/stores/player";
import { useUi } from "@/stores/ui";
import { SeekBar } from "./PlayerBar";

/** Full-window "Now Playing" view with large artwork and synced lyrics. */
export function FullscreenPlayer() {
  const visible = useUi((s) => s.fullscreenPlayer);
  const setVisible = useUi((s) => s.setFullscreenPlayer);
  const track = usePlayer((s) => s.currentTrack);
  const state = usePlayer((s) => s.state);
  const color = useArtworkColor(track?.artworkId, "#1e2321");
  const lyrics = useLyrics(visible ? track?.id : undefined);

  const { mounted, closing } = usePresence(visible && !!track, 240);

  useEffect(() => {
    if (!visible) return;
    const win = getCurrentWindow();
    win.setFullscreen(true).catch(() => {});
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setVisible(false);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      win.setFullscreen(false).catch(() => {});
    };
  }, [visible, setVisible]);

  if (!mounted || !track) return null;
  const { toggle, next, previous, toggleShuffle, cycleRepeat } = usePlayer.getState();
  const playing = state?.status === "playing";

  return (
    <div
      className={cx("tint fixed inset-0 z-[80] flex flex-col overflow-hidden p-10 text-white", closing ? "sheet-out" : "sheet-in")}
      style={{ "--mt-tint": color, background: "linear-gradient(160deg, var(--mt-tint), #000 85%)" } as React.CSSProperties}
    >
      <div aria-hidden className="ambient" style={{ animationPlayState: playing ? "running" : "paused" }} />
      <div className="relative flex justify-end">
        <IconButton label="Exit full screen" onClick={() => setVisible(false)} className="!text-white/80 hover:!text-white">
          <Minimize2 size={20} />
        </IconButton>
      </div>
      <div className="relative flex min-h-0 flex-1 items-center gap-12">
        <CoverArt
          id={track.artworkId}
          alt={track.title}
          className={cx("aspect-square w-[min(42vw,62vh)] shadow-2xl shadow-black/60 transition-[scale] duration-500 ease-out", !playing && "scale-[0.95]")}
          rounded="rounded-lg"
        />
        {lyrics.data && lyrics.data.synced.length > 0 && (
          <div className="scroll-area h-[62vh] min-w-0 flex-1 pr-6">
            <LyricsView lyrics={lyrics.data} />
          </div>
        )}
      </div>
      <div className="relative mt-8">
        <div key={track.id} className="animate-in">
          <div className="text-4xl font-bold">{track.title}</div>
          <div className="mt-1 text-lg text-white/70">{track.artistName}</div>
        </div>
        <SeekBar className="mt-6 !text-white/70" />
        <div className="mt-4 flex items-center justify-center gap-6">
          <IconButton label="Shuffle" active={state?.shuffle} onClick={toggleShuffle}>
            <Shuffle size={22} />
          </IconButton>
          <IconButton label="Previous" onClick={previous} size="lg">
            <SkipBack size={26} fill="currentColor" />
          </IconButton>
          <button type="button" aria-label={playing ? "Pause" : "Play"} onClick={toggle} className="flex h-16 w-16 items-center justify-center rounded-full bg-white text-black transition-transform hover:scale-105 active:scale-95">
            <PlayPauseGlyph playing={playing} size={24} />
          </button>
          <IconButton label="Next" onClick={next} size="lg">
            <SkipForward size={26} fill="currentColor" />
          </IconButton>
          <IconButton label="Repeat" active={state?.repeat !== "off"} onClick={cycleRepeat}>
            {state?.repeat === "one" ? <Repeat1 size={22} /> : <Repeat size={22} />}
          </IconButton>
        </div>
      </div>
    </div>
  );
}
