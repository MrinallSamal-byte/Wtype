//! Measure on-device recognition on 16-bit mono WAV files.
//!
//! `cargo run --release --example bench -- MODEL_DIR FILE.wav...`
//!
//! Each file is decoded twice: all at once, and fed to the live pipeline at
//! speaking speed, timing only the wait after the last sample.
use notype_linux::{
    audio::Tap,
    audio_dsp::resample,
    engine,
    live::{LocalProvider, Session},
    provider::{HttpProvider, Provider},
    recording::wav,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

/// Minimal reader for test files; skips unknown RIFF chunks.
fn read(path: &str) -> Option<(Vec<i16>, u32)> {
    let bytes = std::fs::read(path).ok()?;
    let mut at = 12;
    let mut rate = 16_000;
    while at + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
        let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        match &bytes[at..at + 4] {
            b"fmt " => rate = u32::from_le_bytes(body.get(4..8)?.try_into().ok()?),
            b"data" => {
                let samples = body
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&b| i16::from_le_bytes(b))
                    .collect();
                return Some((samples, rate));
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    None
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("model directory"));
    let load = Instant::now();
    let engine = engine::Handle::start(dir);
    engine.transcribe(vec![0.0; 16_000]).expect("model loads");
    println!("model ready in {:.2}s", load.elapsed().as_secs_f32());
    for path in args {
        let (samples, rate) = read(&path).expect("16-bit mono WAV");
        let floats: Vec<f32> = samples.iter().map(|&s| s as f32 / 32768.0).collect();
        let audio = resample(&floats, rate);
        let seconds = audio.len() as f32 / 16_000.0;

        let start = Instant::now();
        let whole = engine.transcribe(audio).expect("transcription");
        let batch = start.elapsed().as_millis();

        let tap = Tap::new(rate);
        let reader = tap.clone();
        let (partial_tx, partials) = std::sync::mpsc::channel();
        let session = Session::start(
            engine.clone(),
            move || Some(reader.clone()),
            move |text| {
                let _ = partial_tx.send(text);
            },
        );
        let clock = Instant::now();
        for (i, chunk) in samples.chunks(rate as usize / 50).enumerate() {
            tap.samples.lock().unwrap().extend_from_slice(chunk);
            let due = Duration::from_millis(20) * (i as u32 + 1);
            std::thread::sleep(due.saturating_sub(clock.elapsed()));
        }
        // People release the key a moment after their last word.
        std::thread::sleep(Duration::from_millis(250));
        tap.samples
            .lock()
            .unwrap()
            .extend(std::iter::repeat_n(0, rate as usize / 4));
        let recording = wav(&tap.samples.lock().unwrap(), rate).expect("wav");
        let provider = LocalProvider::<HttpProvider>::new(engine.clone(), Some(session), None);
        let release = Instant::now();
        let live = provider.transcribe(recording).expect("live transcription");
        let wait = release.elapsed().as_millis();
        let previews = partials.try_iter().count();

        println!("\n{path}: {seconds:.1}s of speech");
        println!("  all at once : {batch:4} ms  {whole}");
        println!("  live        : {wait:4} ms after release, {previews} previews  {live}");
    }
}
