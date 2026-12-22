//! Recognition that runs while the user is still speaking. Finished phrases are
//! decoded at each pause, so releasing the key only has to handle the last one.

use crate::{
    audio::Tap,
    audio_dsp::{resample, resample_more, Segmenter, RATE},
    engine,
    provider::Provider,
    Error, Result,
};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Audio kept after the last word. A clip that stops on the final syllable
/// often loses it.
const TRAILING: usize = RATE * 3 / 10;
/// New speech beyond this since a preview means the preview is out of date.
const STALE: usize = RATE * 3 / 50;
/// Quiet this long suggests the speaker may be done: decode straight away, so
/// the answer is ready when the key is released.
const SETTLED: usize = RATE * 4 / 25;
const PREVIEW_EVERY: Duration = Duration::from_millis(700);
/// Longer phrases are only decoded once the speaker pauses.
const PREVIEW_LIMIT: usize = RATE * 9;

#[derive(Default)]
struct Progress {
    segmenter: Segmenter,
    committed: Vec<String>,
    /// (where the decoded speech ends, text) of the unfinished phrase.
    preview: Option<(usize, String)>,
}
impl Progress {
    fn text(&self) -> String {
        join(
            self.committed
                .iter()
                .map(String::as_str)
                .chain(self.preview.iter().map(|p| p.1.as_str())),
        )
    }
}

/// A finished phrase ends in a pause. Add silence, never the next phrase's audio.
fn finished(audio: &[f32], range: std::ops::Range<usize>) -> Vec<f32> {
    let mut clip = audio[range].to_vec();
    clip.resize(clip.len() + TRAILING, 0.0);
    clip
}
/// The audio of the unfinished phrase, up to its last word plus a little room.
fn phrase(audio: &[f32], start: usize, speech_end: usize) -> Vec<f32> {
    let end = (speech_end + TRAILING).min(audio.len());
    let mut clip = audio[start..end.max(start)].to_vec();
    clip.resize((speech_end + TRAILING).saturating_sub(start), 0.0);
    clip
}
fn join<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Recognise a long recording phrase by phrase. `progress` receives the words
/// so far and the share done, and returns false to stop.
pub fn transcribe_long(
    engine: &engine::Handle,
    audio: &[f32],
    mut progress: impl FnMut(&str, f32) -> bool,
) -> Result<String> {
    let mut segmenter = Segmenter::default();
    let mut parts: Vec<String> = Vec::new();
    for range in segmenter.scan(audio) {
        let done = range.end as f32 / audio.len() as f32;
        parts.push(engine.transcribe(finished(audio, range))?);
        if !progress(&join(parts.iter().map(String::as_str)), done) {
            return Err(Error::Cancelled);
        }
    }
    let start = segmenter.start().min(audio.len());
    let speech_end = segmenter.speech_end.clamp(start, audio.len());
    if segmenter.has_speech() {
        parts.push(engine.transcribe(phrase(audio, start, speech_end))?);
    } else if parts.is_empty() && audio.len() <= RATE * 30 {
        // A short, very quiet file: let the model judge it.
        parts.push(engine.transcribe(audio.to_vec())?);
    }
    Ok(join(parts.iter().map(String::as_str)))
}

pub struct Session {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Progress>>,
}
impl Session {
    /// `tap` yields the recording once the microphone is open. `partial` receives
    /// the words recognised so far.
    pub fn start(
        engine: engine::Handle,
        tap: impl Fn() -> Option<Tap> + Send + 'static,
        partial: impl Fn(String) + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = std::thread::spawn(move || {
            let mut progress = Progress::default();
            let (mut raw, mut audio) = (Vec::<f32>::new(), Vec::<f32>::new());
            let mut previewed = 0;
            let mut last_preview = Instant::now();
            while !stopping.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(20));
                let Some(tap) = tap() else { continue };
                if let Ok(samples) = tap.samples.lock() {
                    let from = raw.len().min(samples.len());
                    raw.extend(samples[from..].iter().map(|&s| s as f32 / 32768.0));
                }
                resample_more(&raw, tap.rate, &mut audio, false);
                for range in progress.segmenter.scan(&audio) {
                    if stopping.load(Ordering::Acquire) {
                        // Keep the cut; the final pass decodes it.
                        progress.preview = None;
                    }
                    let Ok(text) = engine.transcribe(finished(&audio, range)) else {
                        // The final pass redoes everything and reports the error.
                        return Progress::default();
                    };
                    progress.committed.push(text);
                    progress.preview = None;
                    partial(progress.text());
                }
                let segmenter = &progress.segmenter;
                let (start, speech_end) = (segmenter.start(), segmenter.speech_end);
                let fresh = segmenter.has_speech() && speech_end > previewed + STALE;
                let settled = segmenter.silence() >= SETTLED;
                let due =
                    last_preview.elapsed() >= PREVIEW_EVERY && audio.len() - start <= PREVIEW_LIMIT;
                if fresh && (settled || due) && !stopping.load(Ordering::Acquire) {
                    previewed = speech_end;
                    if let Ok(text) = engine.transcribe(phrase(&audio, start, speech_end)) {
                        progress.preview = Some((speech_end, text));
                        partial(progress.text());
                    }
                    last_preview = Instant::now();
                }
            }
            progress
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }

    /// Decode whatever is not yet covered, given the complete recording.
    fn finish(mut self, engine: &engine::Handle, audio: &[f32]) -> Result<String> {
        self.stop.store(true, Ordering::Release);
        let mut progress = self
            .worker
            .take()
            .and_then(|w| w.join().ok())
            .unwrap_or_default();
        for range in progress.segmenter.scan(audio) {
            progress
                .committed
                .push(engine.transcribe(finished(audio, range))?);
            progress.preview = None;
        }
        let segmenter = &progress.segmenter;
        let start = segmenter.start().min(audio.len());
        let speech_end = segmenter.speech_end.clamp(start, audio.len());
        let last = match progress.preview.take() {
            Some((covered, text)) if speech_end <= covered + STALE => text,
            _ if segmenter.has_speech() => engine.transcribe(phrase(audio, start, speech_end))?,
            // Without any committed phrase, let the model judge even very quiet audio.
            _ if progress.committed.is_empty() => engine.transcribe(audio[start..].to_vec())?,
            _ => String::new(),
        };
        Ok(join(
            progress
                .committed
                .iter()
                .map(String::as_str)
                .chain(std::iter::once(last.as_str())),
        ))
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// Mono PCM16 WAV as written by [`crate::recording::wav`].
pub fn decode_wav(wav: &[u8]) -> Result<(Vec<f32>, u32)> {
    if wav.len() < 44 || &wav[..4] != b"RIFF" || &wav[36..40] != b"data" {
        return Err(Error::Audio);
    }
    let rate = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    let samples = wav[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b) as f32 / 32768.0)
        .collect();
    Ok((samples, rate))
}

/// Speech recognition on this computer, with optional remote text processing.
pub struct LocalProvider<P: Provider> {
    engine: engine::Handle,
    session: Mutex<Option<Session>>,
    cleanup: Option<P>,
}
impl<P: Provider> LocalProvider<P> {
    pub fn new(engine: engine::Handle, session: Option<Session>, cleanup: Option<P>) -> Self {
        Self {
            engine,
            session: Mutex::new(session),
            cleanup,
        }
    }
}
impl<P: Provider> Provider for LocalProvider<P> {
    fn transcribe(&self, wav: Vec<u8>) -> Result<String> {
        let (samples, rate) = decode_wav(&wav)?;
        let audio = resample(&samples, rate);
        match self.session.lock().ok().and_then(|mut s| s.take()) {
            Some(session) => session.finish(&self.engine, &audio),
            None => self.engine.transcribe(audio),
        }
    }
    fn process(&self, raw: &str, selected: Option<&str>, context: &str) -> Result<String> {
        self.cleanup
            .as_ref()
            .ok_or(Error::Invalid(
                "Editing and AI polish need a text model. Configure one in Settings.",
            ))?
            .process(raw, selected, context)
    }
}
