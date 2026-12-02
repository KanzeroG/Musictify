//! Serializable data types shared with the UI.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist_id: String,
    /// Every credited artist, joined for display.
    pub artist_name: String,
    /// Every credited artist in order; the first is `artist_id`.
    pub artists: Vec<ArtistRef>,
    pub album_id: Option<String>,
    pub album_title: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration_ms: u64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub codec: Option<String>,
    pub artwork_id: Option<String>,
    pub liked: bool,
    pub play_count: u32,
    pub last_played_at: Option<i64>,
    pub added_at: i64,
    pub playable: bool,
    /// The audio exists in the user's cloud storage.
    pub in_cloud: bool,
    /// A local audio file exists (user file, offline download or cached copy).
    pub local_file: bool,
    /// "offline" or "cache" when a local copy of cloud audio exists.
    pub download: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumSummary {
    pub id: String,
    pub title: String,
    pub artist_id: String,
    pub artist_name: String,
    pub year: Option<i32>,
    pub artwork_id: Option<String>,
    pub track_count: u32,
    pub duration_ms: u64,
    pub liked: bool,
    pub added_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
    pub track_count: u32,
    pub album_count: u32,
    pub artwork_id: Option<String>,
    pub liked: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub description: String,
    pub folder_id: Option<String>,
    /// Custom artwork, or up to four distinct covers from its tracks for a mosaic.
    pub artwork_id: Option<String>,
    pub mosaic: Vec<String>,
    pub track_count: u32,
    pub duration_ms: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistFolder {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicFolder {
    pub id: String,
    pub path: String,
    pub added_at: i64,
    pub last_scan_at: Option<i64>,
    pub track_count: u32,
}

/// Which set of tracks to list.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum TrackSource {
    All,
    Liked,
    RecentlyAdded,
    RecentlyPlayed,
    /// Cloud songs downloaded for offline playback.
    Downloaded,
    MostPlayed,
    Album(String),
    Artist(String),
    Playlist(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SortField {
    /// The natural order of the source (album order, playlist order, date liked, ...).
    #[default]
    Default,
    Title,
    Artist,
    Album,
    Duration,
    DateAdded,
    PlayCount,
}

#[derive(Clone, Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuery {
    pub source: Option<TrackSource>,
    #[serde(default)]
    pub sort: SortField,
    #[serde(default)]
    pub descending: bool,
    pub filter: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    pub tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub playlists: Vec<Playlist>,
}

#[derive(Clone, Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrackEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub scanned: u32,
    pub added: u32,
    pub updated: u32,
    pub unchanged: u32,
    pub removed: u32,
    pub duplicates: u32,
    pub failed: Vec<ScanFailure>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanFailure {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub folder: String,
    pub processed: u32,
    pub total: u32,
    pub current: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mix {
    pub id: String,
    pub title: String,
    pub description: String,
    pub seed_artist_id: String,
    pub artwork_ids: Vec<String>,
    pub track_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListeningStats {
    pub from: i64,
    pub to: i64,
    pub total_listened_ms: u64,
    pub plays: u32,
    pub distinct_tracks: u32,
    pub top_tracks: Vec<(Track, u32)>,
    pub top_artists: Vec<(ArtistSummary, u32)>,
    pub top_genres: Vec<(String, u32)>,
    /// (day start epoch ms, listened ms)
    pub per_day: Vec<(i64, u64)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryCounts {
    pub tracks: u32,
    pub albums: u32,
    pub artists: u32,
    pub playlists: u32,
    pub liked: u32,
    pub total_bytes: u64,
    pub total_duration_ms: u64,
}
