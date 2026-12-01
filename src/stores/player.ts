import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorMessage } from "@/lib/api";
import type { PlayerState, RepeatMode, Track } from "@/lib/types";
import { toast } from "./ui";

interface PlayerStore {
  state: PlayerState | null;
  /** Last known position and the performance.now() timestamp it was received at. */
  positionMs: number;
  positionAt: number;
  currentTrack: Track | null;
  /** Wall-clock time (ms) when a timed sleep timer fires, derived from engine state. */
  sleepEndsAt: number | null;

  playTracks: (ids: string[], start?: number, opts?: { shuffle?: boolean }) => Promise<void>;
  toggle: () => void;
  next: () => void;
  previous: () => void;
  seek: (ms: number) => void;
  setVolume: (v: number) => void;
  toggleMute: () => void;
  toggleShuffle: () => void;
  cycleRepeat: () => void;
  enqueue: (ids: string[], next: boolean) => Promise<void>;
  patchCurrentTrack: (patch: Partial<Track>) => void;
}

const send = (cmd: Parameters<typeof api.command>[0]) =>
  api.command(cmd).catch((e) => toast(errorMessage(e), "error"));

export const usePlayer = create<PlayerStore>((set, get) => ({
  state: null,
  positionMs: 0,
  positionAt: 0,
  currentTrack: null,
  sleepEndsAt: null,

  playTracks: async (ids, start = 0, opts) => {
    if (ids.length === 0) return;
    try {
      await api.play(ids, start, opts?.shuffle);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  },
  toggle: () => send({ type: "toggle" }),
  next: () => send({ type: "next" }),
  previous: () => send({ type: "previous" }),
  seek: (ms) => {
    // Optimistic: the seek bar must not jump back while waiting for the engine.
    set({ positionMs: ms, positionAt: performance.now() });
    send({ type: "seek", positionMs: Math.max(0, Math.round(ms)) });
  },
  setVolume: (value) => {
    const s = get().state;
    if (s) set({ state: { ...s, volume: value, muted: value === 0 ? s.muted : false } });
    send({ type: "volume", value });
  },
  toggleMute: () => {
    const s = get().state;
    if (s) send({ type: "mute", muted: !s.muted });
  },
  toggleShuffle: () => {
    const s = get().state;
    send({ type: "shuffle", enabled: !(s?.shuffle ?? false) });
  },
  cycleRepeat: () => {
    const order: RepeatMode[] = ["off", "all", "one"];
    const cur = get().state?.repeat ?? "off";
    send({ type: "repeat", mode: order[(order.indexOf(cur) + 1) % order.length] });
  },
  enqueue: async (ids, next) => {
    try {
      const n = await api.enqueue(ids, next);
      toast(next ? `Playing next: ${n === 1 ? "1 song" : `${n} songs`}` : `Added ${n === 1 ? "1 song" : `${n} songs`} to queue`);
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  },
  patchCurrentTrack: (patch) => {
    const t = get().currentTrack;
    if (t) set({ currentTrack: { ...t, ...patch } });
  },
}));

/** Current position, extrapolated from the last engine update while playing. */
export function currentPosition(): number {
  const { state, positionMs, positionAt } = usePlayer.getState();
  if (!state || state.status !== "playing") return positionMs;
  const elapsed = (performance.now() - positionAt) * (state.speed || 1);
  const pos = positionMs + elapsed;
  return state.durationMs ? Math.min(pos, state.durationMs) : pos;
}

let started = false;

/** Subscribe to engine events. Called once at startup. */
export async function startPlayerEvents() {
  if (started) return;
  started = true;
  await listen<PlayerState>("player://state", async ({ payload }) => {
    const prevId = usePlayer.getState().state?.current?.trackId;
    const remaining = payload.sleepTimer?.remainingMs;
    usePlayer.setState({
      state: payload,
      positionMs: payload.positionMs,
      positionAt: performance.now(),
      sleepEndsAt: remaining != null ? Date.now() + remaining : null,
    });
    const id = payload.current?.trackId;
    if (id && id !== prevId) {
      try {
        const track = await api.track(id);
        if (usePlayer.getState().state?.current?.trackId === id) usePlayer.setState({ currentTrack: track });
      } catch {
        usePlayer.setState({ currentTrack: null });
      }
    } else if (!id) {
      usePlayer.setState({ currentTrack: null });
    }
  });
  await listen<{ positionMs: number }>("player://position", ({ payload }) => {
    usePlayer.setState({ positionMs: payload.positionMs, positionAt: performance.now() });
  });
  await listen<{ message: string }>("player://error", ({ payload }) => {
    toast(payload.message, "error");
  });
  // Ask the engine for its current state (e.g. a restored session).
  await api.command({ type: "refresh" });
}
