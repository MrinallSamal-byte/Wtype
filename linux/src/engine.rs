//! On-device speech recognition with NVIDIA Parakeet TDT (ONNX, int8). The model
//! stays loaded on one worker thread; audio never leaves the machine.

use crate::{
    audio_dsp::{Mel, MELS},
    Error, Result,
};
use ort::{
    environment::Environment,
    session::{builder::GraphOptimizationLevel, Session},
    value::Tensor,
};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, OnceLock},
};

pub const MODEL_NAME: &str = "parakeet-tdt-0.6b-v3-int8";
const FILES: [&str; 3] = [
    "encoder-model.int8.onnx",
    "decoder_joint-model.int8.onnx",
    "vocab.txt",
];
const BLANK: &str = "<blk>";

/// `configured` may be empty, meaning the per-user default location.
pub fn model_dir(configured: &str) -> Result<PathBuf> {
    if !configured.trim().is_empty() {
        return Ok(PathBuf::from(configured.trim()));
    }
    crate::config::app_path("XDG_DATA_HOME", ".local/share", "models").map(|p| p.join(MODEL_NAME))
}
pub fn model_present(dir: &Path) -> bool {
    FILES.iter().all(|f| dir.join(f).is_file())
}

fn runtime_library() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH") {
        return Ok(path.into());
    }
    // A copy placed by the user wins, for distributions without a package.
    // Otherwise the newest versioned system library.
    let own = crate::config::app_path("XDG_DATA_HOME", ".local/share", "runtime").ok();
    // Only full paths: Windows ships an old copy that a bare name would find.
    let system = system_folders();
    if let Some(library) = own.and_then(|dir| newest_runtime(&[dir])) {
        return Ok(library);
    }
    newest_runtime(&system).ok_or(Error::Invalid(
        "ONNX Runtime 1.17 or newer is needed. Run the Wtype installer again.",
    ))
}

#[cfg(target_os = "linux")]
fn system_folders() -> Vec<PathBuf> {
    [
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib64",
        "/usr/lib",
        "/usr/local/lib",
    ]
    .map(PathBuf::from)
    .to_vec()
}
#[cfg(target_os = "macos")]
fn system_folders() -> Vec<PathBuf> {
    ["/opt/homebrew/lib", "/usr/local/lib"]
        .map(PathBuf::from)
        .to_vec()
}
/// Beside the program.
#[cfg(windows)]
fn system_folders() -> Vec<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .into_iter()
        .collect()
}

fn is_runtime(name: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case("onnxruntime.dll")
    } else if cfg!(target_os = "macos") {
        name.starts_with("libonnxruntime.") && name.ends_with(".dylib")
    } else {
        name.starts_with("libonnxruntime.so")
    }
}

fn newest_runtime(folders: &[PathBuf]) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = folders
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_runtime)
        })
        .collect();
    found.sort();
    found.pop()
}

fn load_error<T>(_: T) -> Error {
    Error::Invalid("The on-device speech model could not be loaded.")
}
fn run_error<T>(_: T) -> Error {
    Error::Invalid("On-device speech recognition failed.")
}

/// Points stderr at /dev/null until dropped.
#[cfg(unix)]
struct Silence(Option<std::os::fd::OwnedFd>);
#[cfg(unix)]
impl Silence {
    fn stderr() -> Self {
        use std::os::fd::AsFd;
        let saved = std::io::stderr().as_fd().try_clone_to_owned().ok();
        if let (Some(_), Ok(null)) = (&saved, std::fs::File::create("/dev/null")) {
            let _ = rustix::stdio::dup2_stderr(&null);
        }
        Self(saved)
    }
}
#[cfg(unix)]
impl Drop for Silence {
    fn drop(&mut self) {
        if let Some(saved) = &self.0 {
            let _ = rustix::stdio::dup2_stderr(saved);
        }
    }
}
#[cfg(windows)]
struct Silence;
#[cfg(windows)]
impl Silence {
    fn stderr() -> Self {
        Self
    }
}

/// The runtime allows one environment per process, and the model may be loaded
/// again after it was released or when another folder is chosen.
fn environment() -> Result<&'static Environment> {
    static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();
    static SETUP: Mutex<()> = Mutex::new(());
    let _setting_up = SETUP.lock().map_err(load_error)?;
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let environment = ort::init_from(runtime_library()?)
        .map_err(|_| {
            Error::Invalid(
                "The installed ONNX Runtime is too old or damaged. 1.17 or newer is needed.",
            )
        })?
        .with_telemetry(false)
        .build()
        .map_err(load_error)?;
    Ok(ENVIRONMENT.get_or_init(|| environment))
}

/// The allocator keeps freed memory for later; a released model is large
/// enough that the rest of the desktop should get it back.
fn release_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim takes no pointers and may be called from any thread.
    unsafe {
        libc::malloc_trim(0);
    }
}

pub struct Engine {
    encoder: Session,
    decoder: Session,
    vocab: Vec<String>,
    blank: usize,
    mel: Mel,
}
impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        if !model_present(dir) {
            return Err(Error::Invalid(
                "Speech model not found. Set the model folder in Settings.",
            ));
        }
        // Some distribution builds print hundreds of harmless "schema already
        // registered" lines while loading.
        let _quiet = Silence::stderr();
        let environment = environment()?;
        // More threads than this makes this model slower on laptop CPUs.
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 3).clamp(2, 8));
        let session = |file: &str, threads: usize| -> Result<Session> {
            Session::builder(environment)
                .map_err(load_error)?
                .with_optimization_level(GraphOptimizationLevel::Level3)
                .map_err(load_error)?
                .with_intra_threads(threads)
                .map_err(load_error)?
                // Cached work buffers cost about 200 MB and buy no speed here.
                .with_memory_pattern(false)
                .map_err(load_error)?
                .with_execution_providers([ort::ep::CPU::default()
                    .with_arena_allocator(false)
                    .build()])
                .map_err(load_error)?
                .commit_from_file(dir.join(file))
                .map_err(load_error)
        };
        let listing = std::fs::read_to_string(dir.join(FILES[2])).map_err(load_error)?;
        let vocab: Vec<String> = listing
            .lines()
            .filter_map(|line| line.rsplit_once(' ').map(|(token, _)| token.to_owned()))
            .collect();
        let blank = vocab
            .iter()
            .position(|t| t == BLANK)
            .ok_or(Error::Invalid("The speech model vocabulary is invalid."))?;
        Ok(Self {
            encoder: session(FILES[0], threads)?,
            // The decoder is tiny and runs hundreds of times; extra threads only add overhead.
            decoder: session(FILES[1], 1)?,
            vocab,
            blank,
            mel: Mel::default(),
        })
    }

    /// Recognise 16 kHz mono audio.
    pub fn transcribe(&mut self, audio: &[f32]) -> Result<String> {
        if audio.len() < 1600 {
            return Ok(String::new());
        }
        let (features, frames, valid) = self.mel.features(audio);
        let inputs = ort::inputs![
            "audio_signal" => Tensor::from_array(([1usize, MELS, frames], features)).map_err(run_error)?,
            "length" => Tensor::from_array(([1usize], vec![valid as i64])).map_err(run_error)?,
        ];
        let outputs = self.encoder.run(inputs).map_err(run_error)?;
        let (shape, encoded) = outputs["outputs"]
            .try_extract_tensor::<f32>()
            .map_err(run_error)?;
        let (channels, steps) = (shape[1] as usize, shape[2] as usize);
        let (_, lengths) = outputs["encoded_lengths"]
            .try_extract_tensor::<i64>()
            .map_err(run_error)?;
        let length = (lengths[0].max(0) as usize).min(steps);

        let mut state1 = vec![0.0f32; 2 * 640];
        let mut state2 = vec![0.0f32; 2 * 640];
        let mut last = self.blank as i32;
        let mut tokens = Vec::new();
        let (mut t, mut emitted) = (0, 0);
        let mut frame = vec![0.0f32; channels];
        while t < length {
            for (c, value) in frame.iter_mut().enumerate() {
                *value = encoded[c * steps + t];
            }
            let inputs = ort::inputs![
                "encoder_outputs" => Tensor::from_array(([1usize, channels, 1], frame.clone())).map_err(run_error)?,
                "targets" => Tensor::from_array(([1usize, 1], vec![last])).map_err(run_error)?,
                "target_length" => Tensor::from_array(([1usize], vec![1i32])).map_err(run_error)?,
                "input_states_1" => Tensor::from_array(([2usize, 1, 640], state1.clone())).map_err(run_error)?,
                "input_states_2" => Tensor::from_array(([2usize, 1, 640], state2.clone())).map_err(run_error)?,
            ];
            let out = self.decoder.run(inputs).map_err(run_error)?;
            let (_, logits) = out["outputs"]
                .try_extract_tensor::<f32>()
                .map_err(run_error)?;
            let argmax = |values: &[f32]| {
                values
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .map_or(0, |(i, _)| i)
            };
            let token = argmax(&logits[..self.vocab.len()]);
            let skip = argmax(&logits[self.vocab.len()..]);
            if token != self.blank {
                state1.copy_from_slice(
                    out["output_states_1"]
                        .try_extract_tensor::<f32>()
                        .map_err(run_error)?
                        .1,
                );
                state2.copy_from_slice(
                    out["output_states_2"]
                        .try_extract_tensor::<f32>()
                        .map_err(run_error)?
                        .1,
                );
                last = token as i32;
                tokens.push(token);
                emitted += 1;
            }
            if skip > 0 {
                t += skip;
                emitted = 0;
            } else if token == self.blank || emitted >= 10 {
                t += 1;
                emitted = 0;
            }
        }
        Ok(detokenize(&self.vocab, &tokens))
    }
}

fn detokenize(vocab: &[String], tokens: &[usize]) -> String {
    let text: String = tokens
        .iter()
        .filter_map(|&i| vocab.get(i))
        .filter(|t| !(t.starts_with("<|") || t.starts_with('<') && t.ends_with('>')))
        .map(|t| t.replace('\u{2581}', " "))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

enum Job {
    Transcribe(Vec<f32>, mpsc::Sender<Result<String>>),
}
/// Cheap, cloneable access to the one loaded model. Loading starts immediately
/// in the background; requests made meanwhile wait for it.
#[derive(Clone)]
pub struct Handle {
    jobs: mpsc::Sender<Job>,
    state: Arc<Mutex<Option<std::result::Result<(), &'static str>>>>,
}
impl Handle {
    pub fn start(dir: PathBuf) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let state = Arc::new(Mutex::new(None));
        let shared = state.clone();
        std::thread::spawn(move || {
            let engine = Engine::load(&dir).and_then(|mut e| {
                // One silent pass so the first real dictation is not slower.
                e.transcribe(&vec![0.0; 16_000])?;
                Ok(e)
            });
            let message = |e: &Error| match e {
                Error::Invalid(m) => *m,
                _ => "The on-device speech model could not be loaded.",
            };
            let mut engine = match engine {
                Ok(engine) => {
                    if let Ok(mut s) = shared.lock() {
                        *s = Some(Ok(()));
                    }
                    Ok(engine)
                }
                Err(e) => {
                    let m = message(&e);
                    if let Ok(mut s) = shared.lock() {
                        *s = Some(Err(m));
                    }
                    Err(m)
                }
            };
            for Job::Transcribe(audio, reply) in queue {
                let result = match &mut engine {
                    Ok(engine) => engine.transcribe(&audio),
                    Err(m) => Err(Error::Invalid(m)),
                };
                let _ = reply.send(result);
            }
            // Every handle is gone, so the model is no longer wanted.
            drop(engine);
            release_memory();
        });
        Self { jobs, state }
    }
    /// `None` while loading.
    pub fn status(&self) -> Option<std::result::Result<(), &'static str>> {
        self.state.lock().ok().and_then(|s| *s)
    }
    pub fn transcribe(&self, audio: Vec<f32>) -> Result<String> {
        let (reply, result) = mpsc::channel();
        self.jobs
            .send(Job::Transcribe(audio, reply))
            .map_err(run_error)?;
        result.recv().map_err(run_error)?
    }
}
