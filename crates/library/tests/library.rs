//! End-to-end library tests on real, tagged audio files generated with FFmpeg.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use musictify_library::{Library, SortField, TrackEdit, TrackQuery, TrackSource};

fn have_ffmpeg() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok()
}

fn make_cover(path: &Path) {
    let ok = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=0x1db954:s=64x64", "-frames:v", "1"])
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

#[allow(clippy::too_many_arguments)]
fn make_track(
    path: &Path,
    title: &str,
    artist: &str,
    album: &str,
    track: u32,
    genre: &str,
    secs: u32,
    cover: Option<&Path>,
) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency={}:duration={secs}", 200 + track * 50));
    if let Some(c) = cover {
        cmd.arg("-i").arg(c).args(["-map", "0:a", "-map", "1:v", "-c:v", "png", "-disposition:v", "attached_pic"]);
    }
    cmd.args(["-c:a", "flac"])
        .args(["-metadata", &format!("title={title}")])
        .args(["-metadata", &format!("artist={artist}")])
        .args(["-metadata", &format!("album={album}")])
        .args(["-metadata", &format!("track={track}")])
        .args(["-metadata", &format!("genre={genre}")])
        .args(["-metadata", "date=2024"])
        .arg(path);
    assert!(cmd.status().unwrap().success());
}

struct Fixture {
    _dir: tempfile::TempDir,
    music: PathBuf,
    lib: Library,
}

fn fixture() -> Option<Fixture> {
    if !have_ffmpeg() {
        eprintln!("ffmpeg missing; skipping");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    let cover = dir.path().join("cover.png");
    make_cover(&cover);
    make_track(
        &music.join("Aurora/Night Drive/01.flac"),
        "Neon Avenue",
        "Aurora Fields",
        "Night Drive",
        1,
        "Synthwave",
        3,
        Some(&cover),
    );
    make_track(
        &music.join("Aurora/Night Drive/02.flac"),
        "Midnight Signal",
        "Aurora Fields",
        "Night Drive",
        2,
        "Synthwave",
        3,
        Some(&cover),
    );
    make_track(&music.join("Kite/Paper Sky/01.flac"), "Paper Sky", "Kite Lantern", "Paper Sky", 1, "Folk", 2, None);
    std::fs::write(music.join("Kite/Paper Sky/01.lrc"), "[00:00.50]Hello\n[00:01.20]World\n").unwrap();
    std::fs::write(music.join("notes.txt"), "not audio").unwrap();
    let lib = Library::open(&dir.path().join("library.db"), &dir.path().join("artwork")).unwrap();
    Some(Fixture { _dir: dir, music, lib })
}

fn scan(lib: &Library, folder_id: &str) -> musictify_library::ScanReport {
    lib.scan_folder(folder_id, &|_| {}, &AtomicBool::new(false)).unwrap()
}

#[test]
fn deleted_files_that_are_in_the_cloud_stay_as_cloud_tracks() {
    let Some(f) = fixture() else { return };
    let folder = f.lib.add_folder(&f.music).unwrap();
    scan(&f.lib, &folder.id);
    let tracks = f.lib.tracks(&TrackQuery::default()).unwrap();
    let (kept, gone) = (
        tracks.iter().find(|t| t.title == "Neon Avenue").unwrap(),
        tracks.iter().find(|t| t.title == "Midnight Signal").unwrap(),
    );
    f.lib.set_track_cloud(&kept.id, "sha", "audio/neon.flac", None).unwrap();
    std::fs::remove_file(&kept.path).unwrap();
    std::fs::remove_file(&gone.path).unwrap();

    let r = scan(&f.lib, &folder.id);
    assert_eq!(r.removed, 1, "{r:?}");
    let t = f.lib.track(&kept.id).unwrap();
    assert_eq!((t.path.as_str(), t.in_cloud, t.local_file), ("cloud://audio/neon.flac", true, false));
    assert!(f.lib.track(&gone.id).is_err());
}

#[test]
fn several_artists_are_credited_separately() {
    let Some(f) = fixture() else { return };
    make_track(&f.music.join("duo.flac"), "Duet", "Kite Lantern/Nova Reed", "Pair", 1, "Folk", 2, None);
    make_track(&f.music.join("band.flac"), "Loud", "AC/DC", "Volts", 1, "Rock", 2, None);
    let folder = f.lib.add_folder(&f.music).unwrap();
    scan(&f.lib, &folder.id);

    let artists = f.lib.artists().unwrap();
    let names: Vec<_> = artists.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["AC/DC", "Aurora Fields", "Kite Lantern", "Nova Reed"]);
    let by = |name: &str| {
        let id = artists.iter().find(|a| a.name == name).unwrap().id.clone();
        f.lib.tracks(&TrackQuery { source: Some(TrackSource::Artist(id)), ..Default::default() }).unwrap()
    };
    assert_eq!(by("Kite Lantern").len(), 2);
    let duet = by("Nova Reed").remove(0);
    assert_eq!((duet.title.as_str(), duet.artist_name.as_str()), ("Duet", "Kite Lantern, Nova Reed"));
    assert_eq!(f.lib.search("nova", 10).unwrap().tracks.len(), 1);

    // Saving the edit dialog without touching the artist keeps both credits.
    let edit = TrackEdit { title: Some("Duet 2".into()), artist: Some(duet.artist_name.clone()), ..Default::default() };
    assert_eq!(f.lib.update_track(&duet.id, &edit).unwrap().artists.len(), 2);
    let edit = TrackEdit { artist: Some("Solo, The Act; Guest".into()), ..Default::default() };
    let t = f.lib.update_track(&duet.id, &edit).unwrap();
    assert_eq!(t.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Solo, The Act", "Guest"]);
    assert!(!f.lib.artists().unwrap().iter().any(|a| a.name == "Nova Reed"), "unused artist pruned");

    let twice = f.lib.tracks_by_ids(&[t.id.clone(), t.id.clone()]).unwrap();
    assert_eq!(twice.len(), 2, "the same track may appear twice in a playlist");
}

#[test]
fn scan_rescan_and_browse() {
    let Some(f) = fixture() else { return };
    let folder = f.lib.add_folder(&f.music).unwrap();
    let r = scan(&f.lib, &folder.id);
    assert_eq!((r.added, r.failed.len()), (3, 0), "{r:?}");

    let tracks = f.lib.tracks(&TrackQuery::default()).unwrap();
    assert_eq!(tracks.len(), 3);
    let neon = tracks.iter().find(|t| t.title == "Neon Avenue").unwrap();
    assert_eq!(neon.artist_name, "Aurora Fields");
    assert_eq!(neon.album_title.as_deref(), Some("Night Drive"));
    assert_eq!(neon.track_no, Some(1));
    assert_eq!(neon.year, Some(2024));
    assert!(neon.duration_ms.abs_diff(3000) < 100, "{}", neon.duration_ms);
    let art = neon.artwork_id.clone().expect("embedded cover extracted");
    let (art_path, mime) = f.lib.artwork_path(&art).unwrap().unwrap();
    assert!(art_path.exists());
    assert_eq!(mime, "image/png");

    let albums = f.lib.albums().unwrap();
    assert_eq!(albums.len(), 2);
    let nd = albums.iter().find(|a| a.title == "Night Drive").unwrap();
    assert_eq!(nd.track_count, 2);
    let album_tracks =
        f.lib.tracks(&TrackQuery { source: Some(TrackSource::Album(nd.id.clone())), ..Default::default() }).unwrap();
    assert_eq!(album_tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Neon Avenue", "Midnight Signal"]);
    assert_eq!(f.lib.artists().unwrap().len(), 2);

    // Incremental rescan touches nothing.
    let r = scan(&f.lib, &folder.id);
    assert_eq!((r.added, r.updated, r.unchanged), (0, 0, 3));

    // Deleted file disappears; orphaned album/artist are pruned.
    std::fs::remove_file(f.music.join("Kite/Paper Sky/01.flac")).unwrap();
    let r = scan(&f.lib, &folder.id);
    assert_eq!(r.removed, 1);
    assert_eq!(f.lib.albums().unwrap().len(), 1);
    assert_eq!(f.lib.artists().unwrap().len(), 1);
}

#[test]
fn duplicates_moves_and_exclusions() {
    let Some(f) = fixture() else { return };
    let folder = f.lib.add_folder(&f.music).unwrap();
    scan(&f.lib, &folder.id);

    // Byte-identical copy is detected as a duplicate.
    std::fs::copy(f.music.join("Aurora/Night Drive/01.flac"), f.music.join("copy.flac")).unwrap();
    let r = scan(&f.lib, &folder.id);
    assert_eq!((r.added, r.duplicates), (0, 1));

    // Removing a track from the library keeps it out on rescans, file untouched.
    let paper = f.lib.search("paper", 10).unwrap().tracks.remove(0);
    assert_eq!(f.lib.remove_tracks(std::slice::from_ref(&paper.id)).unwrap(), 1);
    assert!(Path::new(&paper.path).exists());
    scan(&f.lib, &folder.id);
    assert!(f.lib.search("paper", 10).unwrap().tracks.is_empty());

    // Explicit import brings it back.
    let r = f.lib.import_files(&[PathBuf::from(&paper.path)], &|_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.added, 1);
}

#[test]
fn search_likes_playlists_history_and_edits() {
    let Some(f) = fixture() else { return };
    let folder = f.lib.add_folder(&f.music).unwrap();
    scan(&f.lib, &folder.id);

    let res = f.lib.search("aur", 10).unwrap();
    assert_eq!(res.tracks.len(), 2, "prefix search on artist");
    assert_eq!(res.artists.len(), 1);
    let res = f.lib.search("midnight sig", 10).unwrap();
    assert_eq!(res.tracks.len(), 1);
    assert!(f.lib.search("synthwave", 10).unwrap().tracks.len() == 2, "genre is searchable");

    let all = f.lib.tracks(&TrackQuery { sort: SortField::Title, ..Default::default() }).unwrap();
    let ids: Vec<String> = all.iter().map(|t| t.id.clone()).collect();

    // Likes
    f.lib.set_favorite("track", &ids[1], true).unwrap();
    let liked = f.lib.tracks(&TrackQuery { source: Some(TrackSource::Liked), ..Default::default() }).unwrap();
    assert_eq!(liked.len(), 1);
    assert!(liked[0].liked);
    assert!(f.lib.set_favorite("bogus", "x", true).is_err());

    // Playlists: add, dedupe, reorder, remove
    let p = f.lib.create_playlist("Road Trip", "", None).unwrap();
    assert_eq!(f.lib.add_to_playlist(&p.id, &ids, true).unwrap(), 3);
    assert_eq!(f.lib.add_to_playlist(&p.id, &ids[..1], true).unwrap(), 0);
    f.lib.move_in_playlist(&p.id, &[2], 0).unwrap();
    assert_eq!(f.lib.playlist_track_ids(&p.id).unwrap(), vec![ids[2].clone(), ids[0].clone(), ids[1].clone()]);
    f.lib.remove_from_playlist(&p.id, &[1]).unwrap();
    let pl = f.lib.playlist(&p.id).unwrap();
    assert_eq!(pl.track_count, 2);
    assert!(!pl.mosaic.is_empty());
    assert!(f.lib.create_playlist("   ", "", None).is_err());

    // History: short skips don't count, real listens do.
    assert!(!f.lib.record_play(&ids[0], 200, false).unwrap());
    assert!(f.lib.record_play(&ids[0], 1600, false).unwrap());
    assert!(f.lib.record_play(&ids[0], 3000, true).unwrap());
    let most = f.lib.tracks(&TrackQuery { source: Some(TrackSource::MostPlayed), ..Default::default() }).unwrap();
    assert_eq!((most.len(), most[0].play_count), (1, 2));
    let stats = f.lib.listening_stats(0, i64::MAX).unwrap();
    assert_eq!((stats.plays, stats.total_listened_ms), (2, 4600));
    let mixes = f.lib.daily_mixes(1_800_000_000_000, 4).unwrap();
    assert!(mixes.is_empty(), "history is older than 90 days relative to this 'now'");

    // Metadata edit persists over rescans.
    let edited =
        f.lib.update_track(&ids[0], &TrackEdit { title: Some("Renamed".into()), ..Default::default() }).unwrap();
    assert_eq!(edited.title, "Renamed");
    let file = edited.path.clone();
    let t = std::fs::File::options().append(true).open(&file).unwrap();
    t.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    scan(&f.lib, &folder.id);
    assert_eq!(f.lib.track(&ids[0]).unwrap().title, "Renamed");
}

#[test]
fn lyrics_and_m3u() {
    let Some(f) = fixture() else { return };
    let audio = f.music.join("Kite/Paper Sky/01.flac");
    let lyrics = musictify_library::lyrics::load(&audio, None).unwrap();
    assert_eq!(lyrics.source, "sidecar");
    assert_eq!(lyrics.synced.len(), 2);
    assert!(musictify_library::lyrics::load(&f.music.join("Aurora/Night Drive/01.flac"), None).is_none());

    let folder = f.lib.add_folder(&f.music).unwrap();
    scan(&f.lib, &folder.id);
    let tracks = f.lib.tracks(&TrackQuery::default()).unwrap();
    let text = musictify_library::m3u::export("Mine", &tracks);
    let (name, paths) = musictify_library::m3u::parse(&text, Path::new("/x/list.m3u8"));
    assert_eq!(name.as_deref(), Some("Mine"));
    assert_eq!(paths.len(), 3);
}
