import {
  Check,
  ListMusic,
  Maximize2,
  MicVocal,
  Moon,
  MonitorSpeaker,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  SquarePlay,
  Volume,
  Volume1,
  Volume2,
  VolumeX,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { CoverArt, LikeIcon, PlayPauseGlyph } from "@/components/motion";
import { cx, IconButton, Slider } from "@/components/ui";
import { trackMenu } from "@/features/trackActions";
import { api, errorMessage } from "@/lib/api";
import { formatDuration } from "@/lib/format";
import type { OutputDevice, SleepTimer } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { currentPosition, usePlayer } from "@/stores/player";
import { toast, useUi } from "@/stores/ui";

export function PlayerBar() {
  return (
    <footer className="grid h-[72px] shrink-0 grid-cols-[minmax(180px,1fr)_minmax(300px,620px)_minmax(180px,1fr)] items-center gap-4 px-2" aria-label="Player">
      <NowPlayingInfo />
      <Transport />
      <ExtraControls />
    </footer>
  );
}

function NowPlayingInfo() {
  const track = usePlayer((s) => s.currentTrack);
  const navigate = useUi((s) => s.navigate);
  const toggleLike = useLibrary((s) => s.toggleLike);
  const toggleRightPanel = useUi((s) => s.toggleRightPanel);
  if (!track) return <div />;
  return (
    <div
      className="flex min-w-0 items-center gap-3 pl-2"
      onContextMenu={(e) => {
        e.preventDefault();
        useUi.getState().openMenu({ x: e.clientX, y: e.clientY, items: trackMenu({ tracks: [track] }) });
      }}
    >
      <button type="button" aria-label="Show Now Playing" onClick={() => toggleRightPanel("nowPlaying")}>
        <CoverArt id={track.artworkId} className="h-14 w-14" />
      </button>
      <div key={track.id} className="min-w-0 animate-in">
        <button
          type="button"
          className="block max-w-full truncate text-sm font-medium text-fg hover:underline"
          onClick={() => track.albumId && navigate({ name: "album", id: track.albumId })}
          title={track.title}
        >
          {track.title}
        </button>
        <button type="button" className="block max-w-full truncate text-xs text-muted hover:text-fg hover:underline" onClick={() => navigate({ name: "artist", id: track.artistId })}>
          {track.artistName}
        </button>
      </div>
      <IconButton label={track.liked ? "Remove from Liked Songs" : "Save to Liked Songs"} size="sm" onClick={() => toggleLike(track)} className={track.liked ? "!text-accent" : ""}>
        <LikeIcon key={track.id} liked={track.liked} size={16} />
      </IconButton>
    </div>
  );
}

function Transport() {
  const state = usePlayer((s) => s.state);
  const { toggle, next, previous, toggleShuffle, cycleRepeat } = usePlayer.getState();
  const playing = state?.status === "playing";
  const disabled = !state?.current;
  const repeat = state?.repeat ?? "off";
  return (
    <div className="flex flex-col items-center gap-1">
      <div className="flex items-center gap-4">
        <IconButton label={state?.shuffle ? "Disable shuffle" : "Enable shuffle"} active={state?.shuffle} onClick={toggleShuffle} disabled={disabled}>
          <Shuffle size={18} />
        </IconButton>
        <IconButton label="Previous" onClick={previous} disabled={disabled}>
          <SkipBack size={20} fill="currentColor" />
        </IconButton>
        <button
          type="button"
          aria-label={playing ? "Pause" : "Play"}
          onClick={toggle}
          disabled={disabled}
          className="flex h-9 w-9 items-center justify-center rounded-full bg-fg text-canvas transition-transform hover:scale-105 active:scale-95 disabled:opacity-50"
        >
          <PlayPauseGlyph playing={playing} size={16} />
        </button>
        <IconButton label="Next" onClick={next} disabled={disabled}>
          <SkipForward size={20} fill="currentColor" />
        </IconButton>
        <IconButton
          label={repeat === "off" ? "Enable repeat" : repeat === "all" ? "Enable repeat one" : "Disable repeat"}
          active={repeat !== "off"}
          onClick={cycleRepeat}
          disabled={disabled}
        >
          {repeat === "one" ? <Repeat1 size={18} /> : <Repeat size={18} />}
        </IconButton>
      </div>
      <SeekBar />
    </div>
  );
}

/** The only component that re-renders every animation frame, and only while playing. */
export function SeekBar({ className }: { className?: string }) {
  const status = usePlayer((s) => s.state?.status);
  const duration = usePlayer((s) => s.state?.durationMs ?? 0);
  const hasTrack = usePlayer((s) => !!s.state?.current);
  usePlayer((s) => s.positionAt); // re-render on engine updates
  const [, setFrame] = useState(0);
  const [drag, setDrag] = useState<number | null>(null);

  useEffect(() => {
    if (status !== "playing" || document.hidden) return;
    let raf = 0;
    let last = 0;
    const loop = (t: number) => {
      // ~4 fps is plenty for a time label and a 1px-precision bar; keeps idle CPU low.
      if (t - last > 250) {
        last = t;
        setFrame((f) => f + 1);
      }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [status]);

  const pos = drag ?? currentPosition();
  return (
    <div className={cx("flex w-full items-center gap-2 text-xs text-muted", className)}>
      <span className="w-10 text-right tabular">{hasTrack ? formatDuration(pos) : "-:--"}</span>
      <Slider
        label="Seek"
        value={pos}
        max={duration}
        step={100}
        onChange={(v) => setDrag(v)}
        onCommit={(v) => {
          setDrag(null);
          if (hasTrack) usePlayer.getState().seek(v);
        }}
      />
      <span className="w-10 tabular">{hasTrack ? formatDuration(duration) : "-:--"}</span>
    </div>
  );
}

function ExtraControls() {
  const route = useUi((s) => s.route);
  const navigate = useUi((s) => s.navigate);
  const back = useUi((s) => s.back);
  const rightPanel = useUi((s) => s.rightPanel);
  const toggleRightPanel = useUi((s) => s.toggleRightPanel);
  const setFullscreen = useUi((s) => s.setFullscreenPlayer);
  const volume = usePlayer((s) => s.state?.volume ?? 0.7);
  const muted = usePlayer((s) => s.state?.muted ?? false);
  const hasTrack = usePlayer((s) => !!s.state?.current);
  const { setVolume, toggleMute } = usePlayer.getState();
  const shown = muted ? 0 : volume;
  const VolIcon = shown === 0 ? VolumeX : shown < 0.34 ? Volume : shown < 0.67 ? Volume1 : Volume2;

  return (
    <div className="flex items-center justify-end gap-1 pr-2">
      <span className="hidden min-[1500px]:contents">
        <IconButton label="Now playing view" active={rightPanel === "nowPlaying"} onClick={() => toggleRightPanel("nowPlaying")}>
          <SquarePlay size={18} />
        </IconButton>
      </span>
      <IconButton
        label="Lyrics"
        active={route.name === "lyrics"}
        disabled={!hasTrack}
        onClick={() => (route.name === "lyrics" ? back() : navigate({ name: "lyrics" }))}
      >
        <MicVocal size={18} />
      </IconButton>
      <IconButton label="Queue" active={rightPanel === "queue"} onClick={() => toggleRightPanel("queue")}>
        <ListMusic size={18} />
      </IconButton>
      <SleepButton />
      <DeviceButton />
      <IconButton label={muted ? "Unmute" : "Mute"} onClick={toggleMute}>
        <VolIcon size={18} />
      </IconButton>
      <div className="w-24 shrink-0">
        <Slider label="Volume" value={Math.round(shown * 100)} max={100} onChange={(v) => setVolume(v / 100)} />
      </div>
      <span className="hidden min-[1500px]:contents">
        <IconButton label="Full screen" disabled={!hasTrack} onClick={() => setFullscreen(true)}>
          <Maximize2 size={16} />
        </IconButton>
      </span>
    </div>
  );
}

function DeviceButton() {
  const [open, setOpen] = useState(false);
  const [devices, setDevices] = useState<OutputDevice[] | null>(null);
  const current = usePlayer((s) => s.state?.outputDevice ?? null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    api.audioDevices().then(setDevices).catch((e) => toast(errorMessage(e), "error"));
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  const choose = async (id: string | null) => {
    setOpen(false);
    try {
      await api.setAudioDevice(id);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  return (
    <div ref={ref} className="relative">
      <IconButton label="Audio output" active={open || current != null} onClick={() => setOpen((o) => !o)}>
        <MonitorSpeaker size={18} />
      </IconButton>
      {open && (
        <div role="menu" className="absolute bottom-11 right-0 z-50 w-72 rounded-lg bg-elevated p-1 shadow-xl shadow-black/50 menu-in origin-bottom-right">
          <div className="px-3 pb-1 pt-2 text-xs font-semibold uppercase tracking-wider text-muted">Audio output</div>
          <DeviceRow label="System default" selected={current == null} onClick={() => choose(null)} />
          {devices === null && <div className="px-3 py-2 text-sm text-muted">Loading devices…</div>}
          {devices?.length === 0 && <div className="px-3 py-2 text-sm text-muted">No output devices found</div>}
          {devices?.map((d) => (
            <DeviceRow key={d.id} label={d.name} hint={d.isDefault ? "Default" : undefined} selected={current === d.id} onClick={() => choose(d.id)} />
          ))}
        </div>
      )}
    </div>
  );
}

function DeviceRow({ label, hint, selected, onClick }: { label: string; hint?: string; selected: boolean; onClick: () => void }) {
  return (
    <button type="button" role="menuitemradio" aria-checked={selected} onClick={onClick} className={cx("flex w-full items-center gap-3 rounded px-3 py-2 text-left text-sm hover:bg-hover", selected && "text-accent")}>
      <span className="flex-1 truncate">{label}</span>
      {hint && <span className="text-xs text-subtle">{hint}</span>}
      {selected && <Check size={16} />}
    </button>
  );
}

const SLEEP_MINUTES = [5, 15, 30, 45, 60];

/** Sleep timer: runs in the Rust engine, so it works while minimized or in the tray. */
function SleepButton() {
  const timer = usePlayer((s) => s.state?.sleepTimer ?? null);
  const endsAt = usePlayer((s) => s.sleepEndsAt);
  const hasTrack = usePlayer((s) => !!s.state?.current);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!endsAt) return;
    const id = window.setInterval(() => tick((t) => t + 1), 15_000);
    return () => window.clearInterval(id);
  }, [endsAt]);

  const minutesLeft = endsAt ? Math.max(1, Math.ceil((endsAt - Date.now()) / 60_000)) : null;
  const label = timer?.endOfTrack ? "Sleep timer: end of track" : minutesLeft ? `Sleep timer: ${minutesLeft} min left` : "Sleep timer";
  const set = (t: SleepTimer | null) => api.command({ type: "sleepTimer", timer: t }).catch((e) => toast(errorMessage(e), "error"));

  return (
    <IconButton
      label={label}
      active={!!timer}
      disabled={!hasTrack && !timer}
      onClick={(e) =>
        useUi.getState().openMenu({
          x: e.clientX - 180,
          y: e.clientY - 300,
          items: [
            ...SLEEP_MINUTES.map((m) => ({ label: `${m} minutes`, onSelect: () => set({ kind: "after", ms: m * 60_000 }) })),
            { label: "End of current track", icon: timer?.endOfTrack ? Check : undefined, onSelect: () => set({ kind: "endOfTrack" }) },
            { label: "", separator: true },
            { label: "Turn off timer", disabled: !timer, onSelect: () => set(null) },
          ],
        })
      }
    >
      <Moon size={17} />
      {minutesLeft && <span className="absolute -right-1 -top-1 rounded-full bg-accent px-1 text-[9px] font-bold leading-[14px] text-on-accent tabular">{minutesLeft}</span>}
    </IconButton>
  );
}
