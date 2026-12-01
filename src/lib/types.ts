// Mirrors the serde models in crates/library and crates/audio-engine (camelCase JSON).

export interface Track {
  id: string;
  path: string;
  title: string;
  artistId: string;
  artistName: string;
  albumId: string | null;
  albumTitle: string | null;
  trackNo: number | null;
  discNo: number | null;
  year: number | null;
  genre: string | null;
  durationMs: number;
  bitrateKbps: number | null;
  sampleRate: number | null;
  codec: string | null;
  artworkId: string | null;
  liked: boolean;
  playCount: number;
  lastPlayedAt: number | null;
  addedAt: number;
  playable: boolean;
}

export interface AlbumSummary {
  id: string;
  title: string;
  artistId: string;
  artistName: string;
  year: number | null;
  artworkId: string | null;
  trackCount: number;
  durationMs: number;
  liked: boolean;
  addedAt: number;
}

export interface ArtistSummary {
  id: string;
  name: string;
  trackCount: number;
  albumCount: number;
  artworkId: string | null;
  liked: boolean;
}

export interface Playlist {
  id: string;
  name: string;
  description: string;
  folderId: string | null;
  artworkId: string | null;
  mosaic: string[];
  trackCount: number;
  durationMs: number;
  createdAt: number;
  updatedAt: number;
}

export interface PlaylistFolder {
  id: string;
  name: string;
  parentId: string | null;
}

export interface MusicFolder {
  id: string;
  path: string;
  addedAt: number;
  lastScanAt: number | null;
  trackCount: number;
}

export type TrackSource =
  | { kind: "all" }
  | { kind: "liked" }
  | { kind: "recentlyAdded" }
  | { kind: "recentlyPlayed" }
  | { kind: "mostPlayed" }
  | { kind: "album"; id: string }
  | { kind: "artist"; id: string }
  | { kind: "playlist"; id: string };

export type SortField = "default" | "title" | "artist" | "album" | "duration" | "dateAdded" | "playCount";

export interface TrackQuery {
  source?: TrackSource;
  sort?: SortField;
  descending?: boolean;
  filter?: string;
  limit?: number;
}

export interface SearchResults {
  tracks: Track[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
  playlists: Playlist[];
}

export interface TrackEdit {
  title?: string;
  artist?: string;
  album?: string;
  albumArtist?: string;
  trackNo?: number;
  discNo?: number;
  year?: number;
  genre?: string;
}

export interface ScanReport {
  scanned: number;
  added: number;
  updated: number;
  unchanged: number;
  removed: number;
  duplicates: number;
  failed: { path: string; reason: string }[];
  cancelled: boolean;
}

export interface ScanProgress {
  folder: string;
  processed: number;
  total: number;
  current: string | null;
}

export interface Mix {
  id: string;
  title: string;
  description: string;
  seedArtistId: string;
  artworkIds: string[];
  trackIds: string[];
}

export interface ListeningStats {
  from: number;
  to: number;
  totalListenedMs: number;
  plays: number;
  distinctTracks: number;
  topTracks: [Track, number][];
  topArtists: [ArtistSummary, number][];
  topGenres: [string, number][];
  perDay: [number, number][];
}

export interface LibraryCounts {
  tracks: number;
  albums: number;
  artists: number;
  playlists: number;
  liked: number;
  totalBytes: number;
  totalDurationMs: number;
}

export interface LyricLine {
  timeMs: number;
  text: string;
}

export interface Lyrics {
  synced: LyricLine[];
  plain: string;
  source: "imported" | "sidecar" | "embedded";
}

// ---- player ----

export type RepeatMode = "off" | "all" | "one";
export type PlaybackStatus = "stopped" | "playing" | "paused";

export interface QueueItem {
  trackId: string;
  path: string;
  durationMs: number | null;
}

export interface PlayerState {
  status: PlaybackStatus;
  current: QueueItem | null;
  positionMs: number;
  durationMs: number | null;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  repeat: RepeatMode;
  speed: number;
  upNext: QueueItem[];
  contextUpcoming: QueueItem[];
  outputDevice: string | null;
}

export interface OutputDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AppPaths {
  root: string;
  database: string;
  artwork: string;
  lyrics: string;
  cache: string;
  backups: string;
}

export type PlayerCommand =
  | { type: "play" }
  | { type: "pause" }
  | { type: "toggle" }
  | { type: "stop" }
  | { type: "next" }
  | { type: "previous" }
  | { type: "seek"; positionMs: number }
  | { type: "volume"; value: number }
  | { type: "mute"; muted: boolean }
  | { type: "shuffle"; enabled: boolean }
  | { type: "repeat"; mode: RepeatMode }
  | { type: "speed"; value: number }
  | { type: "removeUpNext"; index: number }
  | { type: "moveUpNext"; from: number; to: number }
  | { type: "clearUpNext" }
  | { type: "jumpUpNext"; index: number }
  | { type: "jumpContext"; index: number }
  | { type: "refresh" };
