//! Sound out of a file the person picked, decoded by the system's ffmpeg.

use crate::{audio_dsp::RATE, Error, Result};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

/// Longer files are cut off here, which keeps memory use bounded.
pub const MAX_SECONDS: usize = 3600;

pub struct Media {
    /// 16 kHz mono.
    pub audio: Vec<f32>,
    /// The file went on past [`MAX_SECONDS`].
    pub truncated: bool,
}

pub fn decode(path: &Path) -> Result<Media> {
    let mut source = std::ffi::OsString::from("file:");
    source.push(path);
    let mut child = Command::new("ffmpeg")
        // Playlist-like files must not be able to reach the network.
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(source)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "16000", "-f", "s16le"])
        .args(["-t", &(MAX_SECONDS + 1).to_string(), "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::Invalid("Install ffmpeg to transcribe files."),
            _ => Error::Invalid("ffmpeg could not be started."),
        })?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .map(|mut out| out.read_to_end(&mut bytes));
    let finished = child.wait().is_ok_and(|status| status.success());
    if !finished || !matches!(read, Some(Ok(2..))) {
        return Err(Error::Invalid("That file has no sound Typeslip can read."));
    }
    let limit = MAX_SECONDS * RATE;
    let truncated = bytes.len() / 2 > limit;
    let audio = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .take(limit)
        .map(|&sample| i16::from_le_bytes(sample) as f32 / 32768.0)
        .collect();
    Ok(Media { audio, truncated })
}
