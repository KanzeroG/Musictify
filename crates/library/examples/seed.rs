//! Dev tool: index a music folder into a library database without launching the app.
//!
//! `cargo run -p musictify-library --example seed -- <data-dir> <music-dir>`
//! then start the app with `MUSICTIFY_DATA_DIR=<data-dir>`.
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(data), Some(music)) = (args.next(), args.next()) else {
        eprintln!("usage: seed <data-dir> <music-dir>");
        std::process::exit(2);
    };
    let data = PathBuf::from(data);
    let lib = musictify_library::Library::open(&data.join("library.db"), &data.join("artwork")).expect("open library");
    let folder = lib.add_folder(&PathBuf::from(music)).expect("add folder");
    let report = lib.scan_folder(&folder.id, &|_| {}, &AtomicBool::new(false)).expect("scan");
    println!("{report:#?}");
}
