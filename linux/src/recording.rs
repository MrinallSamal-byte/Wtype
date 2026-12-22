use crate::{Error, Result};
pub const MAX_SECONDS: usize = 600;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Recording,
    Transcribing,
    Processing,
}
#[derive(Default)]
pub struct Lifecycle {
    pub phase: Phase,
    generation: u64,
}
impl Lifecycle {
    pub fn start(&mut self) -> Option<u64> {
        if self.phase != Phase::Idle {
            return None;
        }
        self.generation += 1;
        self.phase = Phase::Recording;
        Some(self.generation)
    }
    pub fn stop(&mut self) -> Option<u64> {
        if self.phase != Phase::Recording {
            return None;
        }
        self.phase = Phase::Transcribing;
        Some(self.generation)
    }
    pub fn finish(&mut self, generation: u64) -> bool {
        if self.generation != generation || self.phase == Phase::Idle {
            return false;
        }
        self.phase = Phase::Idle;
        true
    }
    pub fn accepts(&self, generation: u64) -> bool {
        self.generation == generation && self.phase != Phase::Idle
    }
    pub fn cancel(&mut self) {
        self.generation += 1;
        self.phase = Phase::Idle;
    }
}
pub fn pcm16(sample: f32) -> i16 {
    if sample.is_finite() {
        (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16
    } else {
        0
    }
}
pub fn wav(samples: &[i16], rate: u32) -> Result<Vec<u8>> {
    if !(8000..=192000).contains(&rate) || samples.len() > rate as usize * MAX_SECONDS {
        return Err(Error::Invalid("Recording format or length is unsupported."));
    }
    if samples.len() < rate as usize / 10 || !samples.iter().any(|s| s.unsigned_abs() > 32) {
        return Err(Error::Invalid("Recording was empty, too short, or silent."));
    }
    let size = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for sample in samples {
        out.extend(sample.to_le_bytes());
    }
    Ok(out)
}

/// Notices a microphone that is open but hearing nothing, so the speaker finds
/// out now and not after talking for a minute.
#[derive(Default)]
pub struct Hearing {
    heard: bool,
    warned: bool,
}
impl Hearing {
    /// Below this nothing that could be speech has arrived. A muted microphone
    /// reads exactly zero.
    const FLOOR: f32 = 0.004;
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(3);
    /// `Some(true)` when it is time to warn, `Some(false)` when sound arrives
    /// after a warning, otherwise `None`.
    pub fn update(&mut self, elapsed: std::time::Duration, level: f32) -> Option<bool> {
        if self.heard {
            return None;
        }
        if level >= Self::FLOOR {
            self.heard = true;
            return self.warned.then_some(false);
        }
        if !self.warned && elapsed >= Self::PATIENCE {
            self.warned = true;
            return Some(true);
        }
        None
    }
}

/// A backend that stops delivering frames must not leave recording active forever.
#[derive(Default)]
pub struct Watchdog {
    frames: usize,
    last_change: std::time::Duration,
}
impl Watchdog {
    pub fn stalled(&mut self, elapsed: std::time::Duration, frames: usize) -> bool {
        if frames != self.frames {
            self.frames = frames;
            self.last_change = elapsed;
        }
        elapsed.saturating_sub(self.last_change) >= std::time::Duration::from_secs(3)
    }
}
