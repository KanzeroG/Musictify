//! Play a file and print engine events: `cargo run -p musictify-audio --example probe -- FILE`
fn main() {
    let path = std::env::args().nth(1).expect("usage: probe FILE");
    let engine = musictify_audio::AudioEngine::spawn(0.5, None, |ev| println!("{ev:?}"));
    for d in musictify_audio::list_output_devices() {
        println!("device: {d:?}");
    }
    engine.send(musictify_audio::Command::Load {
        items: vec![musictify_audio::QueueItem { track_id: "x".into(), path: path.into(), duration_ms: None }],
        start: 0,
        position_ms: 0,
        autoplay: true,
    });
    std::thread::sleep(std::time::Duration::from_secs(2));
}
