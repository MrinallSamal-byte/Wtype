//! Uses the system's ffmpeg on synthetic sound; skipped where it is missing.

use notype_linux::{media, recording::wav};

fn ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
}

#[test]
fn a_recording_is_decoded_to_sixteen_kilohertz_and_junk_is_refused() {
    if !ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // A colon and spaces must not be read as an ffmpeg protocol.
    let good = dir.path().join("take: one.wav");
    let tone: Vec<i16> = (0..44_100).map(|i| ((i % 100) * 200) as i16).collect();
    std::fs::write(&good, wav(&tone, 44_100).unwrap()).unwrap();
    let decoded = media::decode(&good).unwrap();
    assert!((15_900..=16_100).contains(&decoded.audio.len()));
    assert!(!decoded.truncated);

    let junk = dir.path().join("notes.txt");
    std::fs::write(&junk, "not sound").unwrap();
    assert!(media::decode(&junk).is_err());
    assert!(media::decode(&dir.path().join("missing.mp3")).is_err());
}
