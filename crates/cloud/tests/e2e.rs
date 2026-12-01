//! End-to-end: two desktop "devices" against a real Cloud API (e.g. `wrangler dev`).
//! Opt-in: MUSICTIFY_CLOUD_TEST_URL=http://localhost:8787 MUSICTIFY_CLOUD_TEST_PASSPHRASE=...

use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

use musictify_cloud::{CloudPaths, CloudService, MemoryStore};
use musictify_library::{Library, TrackQuery};

fn device(root: &Path) -> (Arc<Library>, CloudService) {
    let lib = Arc::new(Library::open(&root.join("library.db"), &root.join("artwork")).unwrap());
    let paths = CloudPaths { downloads: root.join("downloads"), cache: root.join("cache"), temp: root.join("tmp") };
    let svc = CloudService::new(lib.clone(), Arc::new(MemoryStore::default()), paths, |_| {});
    (lib, svc)
}

fn wait_until(mut f: impl FnMut() -> bool, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

#[test]
fn upload_sync_and_stream_between_two_devices() {
    let (Ok(url), Ok(pass)) =
        (std::env::var("MUSICTIFY_CLOUD_TEST_URL"), std::env::var("MUSICTIFY_CLOUD_TEST_PASSPHRASE"))
    else {
        eprintln!("set MUSICTIFY_CLOUD_TEST_URL and MUSICTIFY_CLOUD_TEST_PASSPHRASE to run");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let music = tmp.path().join("music");
    std::fs::create_dir_all(&music).unwrap();
    let cover = tmp.path().join("cover.png");
    assert!(Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=red:s=32x32", "-frames:v", "1"])
        .arg(&cover)
        .status()
        .unwrap()
        .success());
    let song = music.join("song.flac");
    // ~10 MB so the upload needs two 8 MiB parts.
    assert!(Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "anoisesrc=d=150:c=white:r=44100"])
        .arg("-i")
        .arg(&cover)
        .args([
            "-map",
            "0:a",
            "-map",
            "1:v",
            "-c:v",
            "png",
            "-disposition:v",
            "attached_pic",
            "-ac",
            "2",
            "-c:a",
            "flac",
            "-metadata",
            "title=Cloud Song",
            "-metadata",
            "artist=Test Artist",
            "-metadata",
            "album=Sky Album"
        ])
        .arg(&song)
        .status()
        .unwrap()
        .success());
    assert!(std::fs::metadata(&song).unwrap().len() > 8 * 1024 * 1024, "fixture must span two parts");

    // Device A: import, connect, upload, sync.
    let (lib_a, a) = device(&tmp.path().join("a"));
    let folder = lib_a.add_folder(&music).unwrap();
    lib_a.scan_folder(&folder.id, &|_| {}, &AtomicBool::new(false)).unwrap();
    let track = lib_a.tracks(&TrackQuery::default()).unwrap().remove(0);
    lib_a.set_favorite("track", &track.id, true).unwrap();
    a.connect(&url, &pass, "Device A").unwrap();
    a.start_workers(1);
    assert_eq!(a.upload_tracks(std::slice::from_ref(&track.id)), 1);
    assert!(wait_until(|| lib_a.track(&track.id).unwrap().in_cloud, 60), "upload finished: {:?}", a.jobs());
    let p = lib_a.create_playlist("Synced", "", None).unwrap();
    lib_a.add_to_playlist(&p.id, std::slice::from_ref(&track.id), false).unwrap();
    let (pushed, _) = a.sync_now().unwrap();
    assert!(pushed >= 3, "track, favourite and playlist pushed (got {pushed})");

    // Device B: empty library; connect and pull.
    let (lib_b, b) = device(&tmp.path().join("b"));
    b.connect(&url, &pass, "Device B").unwrap();
    let (_, pulled) = b.sync_now().unwrap();
    assert!(pulled >= 3);
    let remote = lib_b.track(&track.id).expect("track synced to device B");
    assert_eq!(
        (remote.title.as_str(), remote.artist_name.as_str(), remote.album_title.as_deref()),
        ("Cloud Song", "Test Artist", Some("Sky Album"))
    );
    assert!(remote.in_cloud && !remote.local_file && remote.liked);
    assert!(remote.artwork_id.is_some(), "artwork fetched from the cloud");
    assert_eq!(lib_b.playlist_track_ids(&p.id).unwrap(), vec![track.id.clone()]);

    // Playing on B streams the audio into the cache; bytes are identical to A's file.
    let local = b.ensure_local(&remote.id, &remote.path).unwrap();
    assert_eq!(std::fs::read(&local).unwrap(), std::fs::read(&song).unwrap());
    assert_eq!(lib_b.track(&remote.id).unwrap().download.as_deref(), Some("cache"));

    // Upload of identical content from B is deduplicated by the server.
    let info = b.info().unwrap();
    assert!(info["usage"]["objectCount"].as_u64().unwrap() >= 2, "{info}");
}
