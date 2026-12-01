import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api, errorMessage } from "@/lib/api";
import type { LibraryCounts, Playlist, PlaylistFolder, ScanProgress, ScanReport, Track } from "@/lib/types";
import { usePlayer } from "./player";
import { toast } from "./ui";

interface LibraryStore {
  /** Bumped whenever tracks/albums/artists may have changed; data hooks refetch on change. */
  version: number;
  playlistsVersion: number;
  favoritesVersion: number;
  historyVersion: number;
  counts: LibraryCounts | null;
  playlists: Playlist[];
  playlistFolders: PlaylistFolder[];
  scan: ScanProgress | null;
  loaded: boolean;

  refreshCounts: () => Promise<void>;
  refreshPlaylists: () => Promise<void>;
  toggleLike: (track: Pick<Track, "id" | "liked">) => Promise<boolean>;
}

export const useLibrary = create<LibraryStore>((set, get) => ({
  version: 0,
  playlistsVersion: 0,
  favoritesVersion: 0,
  historyVersion: 0,
  counts: null,
  playlists: [],
  playlistFolders: [],
  scan: null,
  loaded: false,

  refreshCounts: async () => {
    try {
      set({ counts: await api.counts(), loaded: true });
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  },
  refreshPlaylists: async () => {
    const [playlists, playlistFolders] = await Promise.all([api.playlists(), api.playlistFolders()]);
    set({ playlists, playlistFolders });
  },
  toggleLike: async (track) => {
    const liked = !track.liked;
    try {
      await api.setFavorite("track", track.id, liked);
      if (usePlayer.getState().currentTrack?.id === track.id) usePlayer.getState().patchCurrentTrack({ liked });
      set({ favoritesVersion: get().favoritesVersion + 1 });
      get().refreshCounts();
      toast(liked ? "Added to Liked Songs" : "Removed from Liked Songs");
      return liked;
    } catch (e) {
      toast(errorMessage(e), "error");
      return track.liked;
    }
  },
}));

let started = false;

export async function startLibraryEvents() {
  if (started) return;
  started = true;
  const s = useLibrary;
  await listen("library://changed", () => {
    s.setState((st) => ({ version: st.version + 1 }));
    s.getState().refreshCounts();
    s.getState().refreshPlaylists();
  });
  await listen("library://playlists-changed", () => {
    s.setState((st) => ({ playlistsVersion: st.playlistsVersion + 1 }));
    s.getState().refreshPlaylists();
    s.getState().refreshCounts();
  });
  await listen("library://favorites-changed", () => {
    s.setState((st) => ({ favoritesVersion: st.favoritesVersion + 1 }));
  });
  await listen("library://history-changed", () => {
    s.setState((st) => ({ historyVersion: st.historyVersion + 1 }));
  });
  await listen<ScanProgress>("library://scan-progress", ({ payload }) => s.setState({ scan: payload }));
  await listen<ScanReport>("library://scan-finished", ({ payload: r }) => {
    s.setState({ scan: null });
    const parts = [`${r.added} added`];
    if (r.updated) parts.push(`${r.updated} updated`);
    if (r.removed) parts.push(`${r.removed} removed`);
    if (r.duplicates) parts.push(`${r.duplicates} duplicates skipped`);
    if (r.failed.length) parts.push(`${r.failed.length} unreadable`);
    toast(r.cancelled ? "Scan cancelled" : `Library updated — ${parts.join(", ")}`, r.failed.length ? "warning" : "info");
  });
  await listen<string>("library://scan-error", ({ payload }) => {
    s.setState({ scan: null });
    toast(`Scan failed: ${payload}`, "error");
  });
  await Promise.all([s.getState().refreshCounts(), s.getState().refreshPlaylists()]);
}
