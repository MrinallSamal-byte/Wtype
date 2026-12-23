#[cfg(feature = "desktop")]
pub mod audio;
pub mod audio_dsp;
pub mod config;
pub mod credentials;
#[cfg(feature = "desktop")]
pub mod engine;
pub mod history;
#[cfg(feature = "desktop")]
pub mod live;
pub mod media;
pub mod pipeline;
pub mod polish;
// Windows and macOS have their own shortcuts, typing and tray, with the same
// interface as the Linux ones.
#[cfg(feature = "desktop")]
#[cfg_attr(not(target_os = "linux"), path = "desktop/portal.rs")]
pub mod portal;
pub mod provider;
pub mod recording;
#[cfg(feature = "desktop")]
pub mod security;
pub mod shortcuts;
pub mod stats;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Dictation was cancelled. No further provider requests were sent.")]
    Cancelled,
    #[error("{0}")]
    Invalid(&'static str),
    #[error("Could not read or save local data. Check file access and free space.")]
    Storage,
    #[error("Provider connection failed or timed out. Check network, endpoint and timeout.")]
    Network,
    #[error("Provider returned HTTP {0}. Check credentials, model, quota and endpoint.")]
    Http(u16),
    #[error("Provider returned an invalid or oversized response.")]
    Response,
    #[error("Microphone unavailable, disconnected, or using an unsupported format.")]
    Audio,
    #[error("The system key store is unavailable or locked. Unlock it and retry.")]
    Secret,
}
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(feature = "desktop")]
pub mod capture;
#[cfg(feature = "desktop")]
#[cfg_attr(not(target_os = "linux"), path = "desktop/insertion.rs")]
pub mod insertion;
#[cfg(feature = "desktop")]
#[cfg_attr(not(target_os = "linux"), path = "desktop/tray.rs")]
pub mod tray;
#[cfg(feature = "desktop")]
#[cfg_attr(not(target_os = "linux"), path = "desktop/typer.rs")]
pub mod typer;
