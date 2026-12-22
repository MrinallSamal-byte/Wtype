//! Pure signal processing for on-device recognition: resampling, NeMo-compatible
//! log-mel features and the pause detector that splits speech while it is spoken.

pub const RATE: usize = 16_000;
pub const MELS: usize = 128;
const FFT: usize = 512;
const WINDOW: usize = 400;
pub const HOP: usize = 160;

/// Windowed-sinc resampling to 16 kHz. `input` is mono PCM in [-1, 1].
pub fn resample(input: &[f32], from: u32) -> Vec<f32> {
    let mut out = Vec::new();
    resample_more(input, from, &mut out, true);
    out
}

/// Extend `out` with the samples that `input` (the whole recording so far) now
/// determines. Streaming calls produce exactly what one final call would.
pub fn resample_more(input: &[f32], from: u32, out: &mut Vec<f32>, last: bool) {
    let from = from as usize;
    if from == RATE {
        out.extend_from_slice(&input[out.len().min(input.len())..]);
        return;
    }
    if input.is_empty() {
        return;
    }
    let step = from as f64 / RATE as f64;
    // Low-pass at the lower of the two Nyquist frequencies.
    let cutoff = (1.0 / step).min(1.0);
    let half = (16.0 / cutoff).ceil() as isize;
    let length = (input.len() as f64 / step).floor() as usize;
    for n in out.len()..length {
        let centre = n as f64 * step;
        let base = centre.floor() as isize;
        if !last && base + half >= input.len() as isize {
            break;
        }
        let (mut sum, mut weight) = (0.0f64, 0.0f64);
        for k in (base - half + 1)..=(base + half) {
            if k < 0 || k as usize >= input.len() {
                continue;
            }
            let x = k as f64 - centre;
            let t = std::f64::consts::PI * x * cutoff;
            let sinc = if x == 0.0 { 1.0 } else { t.sin() / t };
            let window = 0.5 + 0.5 * (std::f64::consts::PI * x / half as f64).cos();
            let h = sinc * window;
            sum += h * input[k as usize] as f64;
            weight += h;
        }
        out.push(if weight.abs() > 1e-9 {
            (sum / weight) as f32
        } else {
            0.0
        });
    }
}

fn fft(re: &mut [f32; FFT], im: &mut [f32; FFT], cos: &[f32], sin: &[f32]) {
    let mut j = 0;
    for i in 1..FFT {
        let mut bit = FFT >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= FFT {
        let stride = FFT / len;
        for start in (0..FFT).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = (cos[k * stride], -sin[k * stride]);
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

// Slaney mel scale (librosa's default).
fn hz_to_mel(hz: f64) -> f64 {
    if hz < 1000.0 {
        hz * 3.0 / 200.0
    } else {
        15.0 + (hz / 1000.0).ln() / (6.4f64.ln() / 27.0)
    }
}
fn mel_to_hz(mel: f64) -> f64 {
    if mel < 15.0 {
        mel * 200.0 / 3.0
    } else {
        1000.0 * ((mel - 15.0) * (6.4f64.ln() / 27.0)).exp()
    }
}

pub struct Mel {
    window: [f32; FFT],
    cos: Vec<f32>,
    sin: Vec<f32>,
    /// (first bin, weights) for each mel band.
    bands: Vec<(usize, Vec<f32>)>,
}
impl Default for Mel {
    fn default() -> Self {
        let mut window = [0.0; FFT];
        let offset = (FFT - WINDOW) / 2;
        for n in 0..WINDOW {
            window[offset + n] = (0.5
                - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / (WINDOW - 1) as f64).cos())
                as f32;
        }
        let angle = |k: usize| 2.0 * std::f64::consts::PI * k as f64 / FFT as f64;
        let top = hz_to_mel(RATE as f64 / 2.0);
        let edges: Vec<f64> = (0..MELS + 2)
            .map(|i| mel_to_hz(top * i as f64 / (MELS + 1) as f64))
            .collect();
        let bands = (0..MELS)
            .map(|m| {
                let (lo, mid, hi) = (edges[m], edges[m + 1], edges[m + 2]);
                let norm = 2.0 / (hi - lo);
                let weights: Vec<(usize, f32)> = (0..=FFT / 2)
                    .filter_map(|bin| {
                        let f = bin as f64 * RATE as f64 / FFT as f64;
                        let w = ((f - lo) / (mid - lo)).min((hi - f) / (hi - mid));
                        (w > 0.0).then_some((bin, (w * norm) as f32))
                    })
                    .collect();
                (
                    weights.first().map_or(0, |w| w.0),
                    weights.into_iter().map(|w| w.1).collect(),
                )
            })
            .collect();
        Self {
            window,
            cos: (0..FFT / 2).map(|k| angle(k).cos() as f32).collect(),
            sin: (0..FFT / 2).map(|k| angle(k).sin() as f32).collect(),
            bands,
        }
    }
}
impl Mel {
    /// Returns `(features as [MELS][frames], frames, valid_frames)`, normalised per
    /// band over the valid frames, matching the model's training preprocessor.
    pub fn features(&self, samples: &[f32]) -> (Vec<f32>, usize, usize) {
        let mut padded = vec![0.0f32; FFT / 2];
        padded.reserve(samples.len() + FFT / 2);
        let mut previous = 0.0;
        for (i, &s) in samples.iter().enumerate() {
            padded.push(if i == 0 { s } else { s - 0.97 * previous });
            previous = s;
        }
        padded.resize(padded.len() + FFT / 2, 0.0);
        let frames = 1 + samples.len() / HOP;
        let valid = (samples.len() / HOP).max(1);
        let mut out = vec![0.0f32; MELS * frames];
        let (mut re, mut im) = ([0.0f32; FFT], [0.0f32; FFT]);
        let mut power = [0.0f32; FFT / 2 + 1];
        for t in 0..frames {
            let start = t * HOP;
            for i in 0..FFT {
                re[i] = padded.get(start + i).copied().unwrap_or(0.0) * self.window[i];
                im[i] = 0.0;
            }
            fft(&mut re, &mut im, &self.cos, &self.sin);
            for (i, p) in power.iter_mut().enumerate() {
                *p = re[i] * re[i] + im[i] * im[i];
            }
            for (m, (first, weights)) in self.bands.iter().enumerate() {
                let energy: f32 = weights
                    .iter()
                    .zip(&power[*first..])
                    .map(|(w, p)| w * p)
                    .sum();
                out[m * frames + t] = (energy + 2f32.powi(-24)).ln();
            }
        }
        for band in out.chunks_mut(frames) {
            let mean = band[..valid].iter().sum::<f32>() / valid as f32;
            let variance = band[..valid]
                .iter()
                .map(|v| (v - mean).powi(2))
                .sum::<f32>()
                / (valid.max(2) - 1) as f32;
            let scale = 1.0 / (variance.sqrt() + 1e-5);
            for (t, v) in band.iter_mut().enumerate() {
                *v = if t < valid { (*v - mean) * scale } else { 0.0 };
            }
        }
        (out, frames, valid)
    }
}

const BLOCK: usize = RATE / 50; // 20 ms
/// Cuts speech at natural pauses so finished phrases can be recognised while the
/// user is still talking. Positions are sample indices into the 16 kHz stream.
pub struct Segmenter {
    start: usize,
    scanned: usize,
    noise: f32,
    speech_blocks: usize,
    silent_blocks: usize,
    /// End of the last block that contained speech.
    pub speech_end: usize,
    levels: Vec<f32>,
}
impl Default for Segmenter {
    fn default() -> Self {
        Self {
            start: 0,
            scanned: 0,
            noise: 0.003,
            speech_blocks: 0,
            silent_blocks: 0,
            speech_end: 0,
            levels: Vec::new(),
        }
    }
}
impl Segmenter {
    const PAUSE_BLOCKS: usize = 24; // 480 ms
    /// Long phrases are cut at shorter pauses so the last one stays quick.
    const SHORT_PAUSE_BLOCKS: usize = 16; // 320 ms
    const LONG_PHRASE: usize = RATE * 7;
    const MIN_SPEECH_BLOCKS: usize = 75; // 1.5 s
    const MAX_SEGMENT: usize = RATE * 16;

    /// How long it has been quiet, in samples.
    pub fn silence(&self) -> usize {
        self.silent_blocks * BLOCK
    }

    pub fn start(&self) -> usize {
        self.start
    }
    pub fn has_speech(&self) -> bool {
        self.speech_blocks > 0
    }

    /// `audio` is the whole recording so far. Returns completed segment ranges.
    pub fn scan(&mut self, audio: &[f32]) -> Vec<std::ops::Range<usize>> {
        let mut done = Vec::new();
        while self.scanned + BLOCK <= audio.len() {
            let block = &audio[self.scanned..self.scanned + BLOCK];
            let rms = (block.iter().map(|s| s * s).sum::<f32>() / BLOCK as f32).sqrt();
            self.scanned += BLOCK;
            // Follow the room: drop quickly to quieter levels, rise very slowly.
            self.noise = if rms < self.noise {
                0.7 * self.noise + 0.3 * rms
            } else {
                self.noise * 1.001
            }
            .clamp(0.0005, 0.03);
            self.levels.push(rms);
            if rms > (self.noise * 3.0).max(0.006) {
                self.speech_blocks += 1;
                self.silent_blocks = 0;
                self.speech_end = self.scanned;
            } else {
                self.silent_blocks += 1;
            }
            let pause = if self.scanned - self.start > Self::LONG_PHRASE {
                Self::SHORT_PAUSE_BLOCKS
            } else {
                Self::PAUSE_BLOCKS
            };
            if self.silent_blocks >= pause && self.speech_blocks >= Self::MIN_SPEECH_BLOCKS {
                // Cut in the middle of the pause so no word is clipped.
                let cut = self.scanned - self.silent_blocks * BLOCK / 2;
                done.push(self.start..cut);
                self.restart(cut);
            } else if self.scanned - self.start >= Self::MAX_SEGMENT {
                // No pause: cut at the quietest point of the last five seconds.
                let window = (5 * RATE / BLOCK).min(self.levels.len());
                let from = self.levels.len() - window;
                let quiet = self.levels[from..]
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(window - 1, |(i, _)| i);
                let cut = self.scanned - (window - 1 - quiet) * BLOCK;
                done.push(self.start..cut);
                self.restart(cut);
                self.speech_blocks = 1;
            }
        }
        done
    }
    fn restart(&mut self, cut: usize) {
        self.start = cut;
        self.speech_blocks = 0;
        self.silent_blocks = 0;
        self.levels.clear();
    }
}
