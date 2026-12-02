// Typed wrappers around Musictify's Tauri commands. Every backend call goes through here.
import { invoke } from "@tauri-apps/api/core";
import type {
  AlbumSummary,
  CloudDevice,
  CloudInfo,
  CloudSettings,
  CloudStatus,
  Job,
  AppPaths,
  ArtistSummary,
  LibraryCounts,
  ListeningStats,
  Lyrics,
  Mix,
  MusicFolder,
  OutputDevice,
  PlayerCommand,
  Playlist,
  PlaylistFolder,
  SearchResults,
  Track,
  TrackEdit,
  TrackQuery,
} from "./types";

/** Serialise a TrackSource the way serde's adjacently tagged enum expects. */
function query(q: TrackQuery) {
  return { ...q, source: q.source ?? { kind: "all" } };
}

export const api = {
  // library
  counts: () => invoke<LibraryCounts>("library_counts"),
  tracks: (q: TrackQuery = {}) => invoke<Track[]>("list_tracks", { query: query(q) }),
  track: (id: string) => invoke<Track>("get_track", { id }),
  tracksByIds: (ids: string[]) => invoke<Track[]>("tracks_by_ids", { ids }),
  albums: () => invoke<AlbumSummary[]>("list_albums"),
  recentlyAddedAlbums: (limit: number) => invoke<AlbumSummary[]>("recently_added_albums", { limit }),
  likedAlbums: () => invoke<AlbumSummary[]>("liked_albums"),
  album: (id: string) => invoke<AlbumSummary>("get_album", { id }),
  artists: () => invoke<ArtistSummary[]>("list_artists"),
  likedArtists: () => invoke<ArtistSummary[]>("liked_artists"),
  artist: (id: string) => invoke<ArtistSummary>("get_artist", { id }),
  artistAlbums: (id: string) => invoke<AlbumSummary[]>("artist_albums", { id }),
  search: (q: string, limit?: number) => invoke<SearchResults>("search", { query: q, limit }),
  setFavorite: (entity: "track" | "album" | "artist", id: string, liked: boolean) =>
    invoke<void>("set_favorite", { entity, id, liked }),
  related: (id: string, limit?: number) => invoke<Track[]>("related_tracks", { id, limit }),
  mixes: () => invoke<Mix[]>("daily_mixes"),
  stats: (from: number, to: number) => invoke<ListeningStats>("listening_stats", { from, to }),
  clearHistory: () => invoke<void>("clear_history"),

  // editing
  updateTrack: (id: string, edit: TrackEdit) => invoke<Track>("update_track", { id, edit }),
  removeTracks: (ids: string[]) => invoke<number>("remove_tracks", { ids }),
  revealTrack: (id: string) => invoke<void>("reveal_track", { id }),

  // lyrics
  lyrics: (id: string) => invoke<Lyrics | null>("get_lyrics", { id }),
  importLyrics: (id: string, path: string) => invoke<Lyrics | null>("import_lyrics", { id, path }),

  // folders
  folders: () => invoke<MusicFolder[]>("list_folders"),
  addFolder: (path: string) => invoke<MusicFolder>("add_folder", { path }),
  removeFolder: (id: string) => invoke<void>("remove_folder", { id }),
  rescanFolder: (id: string) => invoke<void>("rescan_folder", { id }),
  rescanAll: () => invoke<void>("rescan_all"),
  importPaths: (paths: string[]) => invoke<void>("import_paths", { paths }),
  cancelScan: () => invoke<void>("cancel_scan"),

  // playlists
  playlists: () => invoke<Playlist[]>("list_playlists"),
  playlist: (id: string) => invoke<Playlist>("get_playlist", { id }),
  createPlaylist: (name: string, opts: { description?: string; folderId?: string | null; trackIds?: string[] } = {}) =>
    invoke<Playlist>("create_playlist", {
      name,
      description: opts.description ?? null,
      folderId: opts.folderId ?? null,
      trackIds: opts.trackIds ?? null,
    }),
  updatePlaylist: (id: string, patch: { name?: string; description?: string; folderId?: string | null }) =>
    invoke<Playlist>("update_playlist", { id, patch }),
  deletePlaylist: (id: string) => invoke<void>("delete_playlist", { id }),
  setPlaylistArtwork: (id: string, path: string | null) => invoke<Playlist>("set_playlist_artwork", { id, path }),
  addToPlaylist: (id: string, trackIds: string[], skipDuplicates = true) =>
    invoke<number>("add_to_playlist", { id, trackIds, skipDuplicates }),
  removeFromPlaylist: (id: string, positions: number[]) => invoke<void>("remove_from_playlist", { id, positions }),
  moveInPlaylist: (id: string, positions: number[], to: number) => invoke<void>("move_in_playlist", { id, positions, to }),
  playlistFolders: () => invoke<PlaylistFolder[]>("list_playlist_folders"),
  createPlaylistFolder: (name: string) => invoke<PlaylistFolder>("create_playlist_folder", { name }),
  renamePlaylistFolder: (id: string, name: string) => invoke<void>("rename_playlist_folder", { id, name }),
  deletePlaylistFolder: (id: string) => invoke<void>("delete_playlist_folder", { id }),
  exportPlaylistM3u: (id: string, path: string) => invoke<void>("export_playlist_m3u", { id, path }),
  importM3u: (path: string) =>
    invoke<{ playlist: Playlist; added: number; missing: number }>("import_m3u", { path }),

  // player
  play: (trackIds: string[], start = 0, shuffle?: boolean) =>
    invoke<void>("player_load", { trackIds, start, shuffle: shuffle ?? null }),
  command: (command: PlayerCommand) => invoke<void>("player_command", { command }),
  enqueue: (trackIds: string[], next: boolean) => invoke<number>("player_enqueue", { trackIds, next }),
  audioDevices: () => invoke<OutputDevice[]>("list_audio_devices"),
  setAudioDevice: (id: string | null) => invoke<void>("set_audio_device", { id }),

  // cloud (optional Cloud Mode)
  cloudStatus: () => invoke<CloudStatus>("cloud_status"),
  cloudTestUrl: (url: string) => invoke<unknown>("cloud_test_url", { url }),
  cloudConnect: (url: string, passphrase: string, deviceName: string) => invoke<CloudStatus>("cloud_connect", { url, passphrase, deviceName }),
  cloudDisconnect: () => invoke<void>("cloud_disconnect"),
  cloudInfo: () => invoke<CloudInfo>("cloud_info"),
  cloudDevices: () => invoke<{ devices: CloudDevice[] }>("cloud_devices"),
  cloudRevokeDevice: (id: string) => invoke<void>("cloud_revoke_device", { id }),
  cloudUpdateSettings: (patch: Partial<CloudSettings>) => invoke<CloudSettings>("cloud_update_settings", { patch }),
  cloudUpload: (trackIds: string[]) => invoke<number>("cloud_upload", { trackIds }),
  cloudUploadMissing: () => invoke<number>("cloud_upload_missing"),
  cloudDownload: (trackIds: string[]) => invoke<number>("cloud_download", { trackIds }),
  cloudRemoveDownload: (trackId: string) => invoke<void>("cloud_remove_download", { trackId }),
  cloudDelete: (trackId: string) => invoke<void>("cloud_delete", { trackId }),
  cloudJobs: () => invoke<Job[]>("cloud_jobs"),
  cloudCancelJob: (id: number) => invoke<void>("cloud_cancel_job", { id }),
  cloudCancelAllJobs: () => invoke<void>("cloud_cancel_all_jobs"),
  cloudRetryJob: (id: number) => invoke<void>("cloud_retry_job", { id }),
  cloudClearJobs: () => invoke<void>("cloud_clear_jobs"),
  cloudSyncNow: () => invoke<[number, number]>("cloud_sync_now"),
  cloudResync: () => invoke<[number, number]>("cloud_resync"),

  // settings
  settings: () => invoke<Record<string, unknown>>("get_settings"),
  setSetting: (key: string, value: unknown) => invoke<void>("set_setting", { key, value }),
  paths: () => invoke<AppPaths>("app_paths"),
};

/** Normalise an unknown thrown value (commands reject with a string) into a message. */
export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong";
}
