use crate::{
    recording::{pcm16, wav, MAX_SECONDS},
    Error, Result,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    Arc, Mutex,
};
pub fn devices() -> Result<Vec<String>> {
    cpal::default_host()
        .input_devices()
        .map_err(|_| Error::Audio)?
        .map(|d| d.name().map_err(|_| Error::Audio))
        .collect()
}
/// Read access to a recording in progress, for live recognition and the meter.
#[derive(Clone)]
pub struct Tap {
    pub samples: Arc<Mutex<Vec<i16>>>,
    pub rate: u32,
    level: Arc<AtomicU32>,
}
impl Tap {
    pub fn new(rate: u32) -> Self {
        Self {
            samples: Arc::default(),
            rate,
            level: Arc::default(),
        }
    }
    /// RMS of the most recent audio block, 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }
    pub fn set_level(&self, value: f32) {
        self.level.store(value.to_bits(), Ordering::Relaxed);
    }
}
pub struct Recorder {
    level: Arc<AtomicU32>,
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<i16>>>,
    failed: Arc<AtomicBool>,
    full: Arc<AtomicBool>,
    rate: u32,
    frames: Arc<AtomicUsize>,
}
impl Recorder {
    pub fn start(name: &str) -> Result<Self> {
        let host = cpal::default_host();
        let device = if name.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices()
                .map_err(|_| Error::Audio)?
                .find(|d| d.name().is_ok_and(|n| n == name))
        }
        .ok_or(Error::Audio)?;
        let supported = device.default_input_config().map_err(|_| Error::Audio)?;
        let rate = supported.sample_rate().0;
        let channels = supported.channels() as usize;
        if !(8000..=192000).contains(&rate) || channels == 0 {
            return Err(Error::Audio);
        }
        let samples = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * MAX_SECONDS)));
        let failed = Arc::new(AtomicBool::new(false));
        let full = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicUsize::new(0));
        let level = Arc::new(AtomicU32::new(0));
        let config: cpal::StreamConfig = supported.clone().into();
        macro_rules! build {
            ($ty:ty, $convert:expr) => {{
                let samples = samples.clone();
                let failed_cb = failed.clone();
                let full_cb = full.clone();
                let frames_cb = frames.clone();
                let level_cb = level.clone();
                // Audio that arrived while a reader held the buffer.
                let mut pending: Vec<i16> = Vec::new();
                device.build_input_stream(
                    &config,
                    move |data: &[$ty], _| {
                        frames_cb.fetch_add(data.len() / channels, Ordering::Relaxed);
                        let (mut energy, mut count) = (0.0f32, 0usize);
                        for frame in data.chunks_exact(channels) {
                            let value = frame.iter().map($convert).sum::<f32>() / channels as f32;
                            energy += value * value;
                            count += 1;
                            pending.push(pcm16(value));
                        }
                        if count > 0 {
                            level_cb
                                .store((energy / count as f32).sqrt().to_bits(), Ordering::Relaxed);
                        }
                        if let Ok(mut buffer) = samples.try_lock() {
                            let room = (rate as usize * MAX_SECONDS).saturating_sub(buffer.len());
                            if pending.len() > room {
                                full_cb.store(true, Ordering::Relaxed);
                                pending.truncate(room);
                            }
                            buffer.append(&mut pending);
                        } else if pending.len() > rate as usize * 5 {
                            failed_cb.store(true, Ordering::Relaxed);
                        }
                    },
                    {
                        let failed = failed.clone();
                        move |_| {
                            failed.store(true, Ordering::Relaxed);
                        }
                    },
                    None,
                )
            }};
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build!(f32, |s: &f32| *s),
            cpal::SampleFormat::I16 => build!(i16, |s: &i16| *s as f32 / 32768.0),
            cpal::SampleFormat::U16 => build!(u16, |s: &u16| (*s as f32 - 32768.0) / 32768.0),
            cpal::SampleFormat::I32 => build!(i32, |s: &i32| (*s as f64 / 2_147_483_648.0) as f32),
            cpal::SampleFormat::U8 => build!(u8, |s: &u8| (*s as f32 - 128.0) / 128.0),
            cpal::SampleFormat::F64 => build!(f64, |s: &f64| *s as f32),
            _ => return Err(Error::Audio),
        }
        .map_err(|_| Error::Audio)?;
        stream.play().map_err(|_| Error::Audio)?;
        Ok(Self {
            stream,
            samples,
            failed,
            full,
            rate,
            frames,
            level,
        })
    }
    pub fn tap(&self) -> Tap {
        Tap {
            samples: self.samples.clone(),
            rate: self.rate,
            level: self.level.clone(),
        }
    }
    pub fn frames(&self) -> usize {
        self.frames.load(Ordering::Relaxed)
    }
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
    pub fn full(&self) -> bool {
        self.full.load(Ordering::Relaxed)
    }
    pub fn stop(self) -> Result<Vec<u8>> {
        drop(self.stream);
        if self.failed.load(Ordering::Relaxed) {
            return Err(Error::Audio);
        }
        wav(&self.samples.lock().map_err(|_| Error::Audio)?, self.rate)
    }
}
