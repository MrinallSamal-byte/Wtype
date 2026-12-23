use crate::{
    polish::{Snippet, Style},
    shortcuts::Extra,
    Error, Result,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX_CONFIG_BYTES: usize = 524_288;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub schema: u32,
    pub transcription_url: String,
    pub cleanup_url: String,
    pub transcription_model: String,
    pub cleanup_model: String,
    pub language: String,
    pub output_language: String,
    pub microphone: String,
    pub exact_wording: bool,
    pub custom_prompt: String,
    pub vocabulary: Vec<String>,
    pub timeout_seconds: u64,
    pub save_history: bool,
    pub hold_shortcut: String,
    pub toggle_shortcut: String,
    /// Optional shortcuts; empty means none. Left out of the file when unused,
    /// so an older Wtype can still read it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub paste_shortcut: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cancel_shortcut: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edit_shortcut: String,
    pub setup_complete: bool,
    pub run_in_background: bool,
    pub recording_popup: bool,
    pub automatic_insertion: bool,
    /// "local" recognises on this computer; "cloud" uses the provider below.
    pub engine: String,
    /// Speech model folder; blank uses the per-user data folder.
    pub model_dir: String,
    /// Send local transcripts to the cleanup provider as well.
    pub ai_polish: bool,
    /// "paste", "type" or "copy".
    pub delivery: String,
    pub remove_fillers: bool,
    pub spoken_commands: bool,
    pub style: Style,
    pub snippets: Vec<Snippet>,
    pub floating_bar: bool,
    /// Release the speech model after a while without dictation.
    pub free_memory_when_idle: bool,
    /// Ask for the global shortcuts again at launch.
    pub shortcuts_enabled: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema: 1,
            transcription_url: "https://api.groq.com/openai/v1".into(),
            cleanup_url: "https://api.groq.com/openai/v1".into(),
            transcription_model: "whisper-large-v3".into(),
            cleanup_model: "openai/gpt-oss-20b".into(),
            language: String::new(),
            output_language: String::new(),
            microphone: String::new(),
            exact_wording: false,
            custom_prompt: String::new(),
            vocabulary: vec![],
            timeout_seconds: 20,
            save_history: false,
            hold_shortcut: HOLD_SHORTCUT.into(),
            toggle_shortcut: TOGGLE_SHORTCUT.into(),
            paste_shortcut: String::new(),
            cancel_shortcut: String::new(),
            edit_shortcut: String::new(),
            setup_complete: false,
            run_in_background: RUN_IN_BACKGROUND,
            recording_popup: true,
            automatic_insertion: false,
            engine: "local".into(),
            model_dir: String::new(),
            ai_polish: false,
            delivery: "paste".into(),
            remove_fillers: true,
            spoken_commands: true,
            style: Style::Standard,
            snippets: vec![],
            floating_bar: true,
            free_memory_when_idle: true,
            shortcuts_enabled: false,
        }
    }
}
/// Two keys each, and none is taken by a stock desktop: Windows keeps Win+Z,
/// and macOS uses Ctrl+Space to change the input language.
#[cfg(target_os = "linux")]
const HOLD_SHORTCUT: &str = "CTRL+space";
#[cfg(target_os = "linux")]
const TOGGLE_SHORTCUT: &str = "LOGO+z";
#[cfg(windows)]
const HOLD_SHORTCUT: &str = "CTRL+space";
#[cfg(windows)]
const TOGGLE_SHORTCUT: &str = "CTRL+F8";
#[cfg(target_os = "macos")]
const HOLD_SHORTCUT: &str = "ALT+space";
#[cfg(target_os = "macos")]
const TOGGLE_SHORTCUT: &str = "ALT+z";
/// Without a tray to return through, closing the window quits.
const RUN_IN_BACKGROUND: bool = cfg!(target_os = "linux");

impl Config {
    /// The optional shortcuts that have been set.
    pub fn extra_shortcuts(&self) -> Vec<(Extra, String)> {
        Extra::ALL
            .into_iter()
            .filter_map(|extra| {
                let keys = match extra {
                    Extra::PasteLast => &self.paste_shortcut,
                    Extra::Cancel => &self.cancel_shortcut,
                    // Voice editing is only on Linux.
                    Extra::EditSelection if cfg!(target_os = "linux") => &self.edit_shortcut,
                    Extra::EditSelection => return None,
                };
                (!keys.is_empty()).then(|| (extra, keys.clone()))
            })
            .collect()
    }
    /// Settings saved with the old three- and four-key defaults move to the
    /// short ones. Keys the person chose themselves are left alone.
    fn adopt_short_shortcuts(&mut self) {
        // Only Linux ever saved the old defaults.
        if cfg!(target_os = "linux")
            && self.hold_shortcut == "CTRL+ALT+space"
            && self.toggle_shortcut == "CTRL+ALT+SHIFT+space"
        {
            self.hold_shortcut = HOLD_SHORTCUT.into();
            self.toggle_shortcut = TOGGLE_SHORTCUT.into();
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema != 1 {
            return Err(Error::Invalid("Unsupported settings version."));
        }
        if !matches!(self.engine.as_str(), "local" | "cloud") {
            return Err(Error::Invalid("Choose on-device or cloud recognition."));
        }
        if !matches!(self.delivery.as_str(), "paste" | "type" | "copy") {
            return Err(Error::Invalid("Choose how text is delivered."));
        }
        if self.model_dir.len() > 4096 || self.model_dir.chars().any(char::is_control) {
            return Err(Error::Invalid("Model folder is invalid."));
        }
        if self.snippets.len() > 100
            || self.snippets.iter().any(|s| {
                s.trigger.trim().is_empty()
                    || s.trigger.len() > 100
                    || s.text.is_empty()
                    || s.text.len() > 4000
                    || s.text.contains('\0')
            })
        {
            return Err(Error::Invalid(
                "Snippets allow up to 100 entries: a short trigger and up to 4000 characters.",
            ));
        }
        endpoint(&self.transcription_url, "audio/transcriptions")?;
        endpoint(&self.cleanup_url, "chat/completions")?;
        if !(1..=600).contains(&self.timeout_seconds) {
            return Err(Error::Invalid("Timeout must be 1–600 seconds."));
        }
        for model in [&self.transcription_model, &self.cleanup_model] {
            if model.trim().is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
                return Err(Error::Invalid("Enter a valid provider model ID."));
            }
        }
        if self.custom_prompt.len() > 32_000
            || self.output_language.len() > 80
            || self.language.len() > 16
        {
            return Err(Error::Invalid("Prompt or language is too long."));
        }
        if self.microphone.len() > 1024 || self.microphone.chars().any(char::is_control) {
            return Err(Error::Invalid("Microphone identifier is invalid."));
        }
        if self.vocabulary.len() > 500
            || self
                .vocabulary
                .iter()
                .any(|w| w.trim().is_empty() || w.len() > 200 || w.chars().any(char::is_control))
        {
            return Err(Error::Invalid(
                "Vocabulary allows up to 500 terms of 200 bytes, one per line.",
            ));
        }
        let required = [&self.hold_shortcut, &self.toggle_shortcut];
        let extras = [
            &self.paste_shortcut,
            &self.cancel_shortcut,
            &self.edit_shortcut,
        ];
        let used: Vec<&String> = required
            .into_iter()
            .chain(extras.into_iter().filter(|s| !s.is_empty()))
            .collect();
        if used.iter().enumerate().any(|(i, keys)| {
            keys.trim().is_empty()
                || keys.len() > 100
                || keys.chars().any(char::is_control)
                || used[..i].iter().any(|k| k.eq_ignore_ascii_case(keys))
        }) {
            return Err(Error::Invalid(
                "Choose a different shortcut combination for each action.",
            ));
        }
        Ok(())
    }
    pub fn load(path: &Path) -> Result<Self> {
        match fs::File::open(path) {
            Ok(file) => {
                let bytes = read_bounded(file, MAX_CONFIG_BYTES)?;
                let mut value: Self = serde_json::from_slice(&bytes).map_err(|_| {
                    Error::Invalid(
                        "Settings are invalid. Preserve the file and repair it before starting.",
                    )
                })?;
                value.adopt_short_shortcuts();
                value.validate()?;
                Ok(value)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err(Error::Storage),
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| Error::Storage)?;
        if bytes.len() > MAX_CONFIG_BYTES {
            return Err(Error::Storage);
        }
        atomic_save(path, &bytes)
    }
}
pub fn endpoint(base: &str, suffix: &str) -> Result<url::Url> {
    if base.len() > 2048 || base.chars().any(char::is_control) {
        return Err(Error::Invalid("Provider URL is invalid or too long."));
    }
    let mut url =
        url::Url::parse(base.trim()).map_err(|_| Error::Invalid("Provider URL is invalid."))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if (url.scheme() != "https" && !(url.scheme() == "http" && local))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid(
            "Use HTTPS (or HTTP on localhost), without embedded credentials, query or fragment.",
        ));
    }
    url.set_path(&format!("{}/{}", url.path().trim_end_matches('/'), suffix));
    Ok(url)
}
/// A text model on this computer needs no key and may be slow to answer.
pub fn is_loopback(url: &str) -> bool {
    url::Url::parse(url.trim())
        .is_ok_and(|u| matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
}
pub fn read_bounded(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Storage)?;
    if bytes.len() > limit {
        return Err(Error::Storage);
    }
    Ok(bytes)
}
pub fn app_path(kind: &str, fallback: &str, file: &str) -> Result<PathBuf> {
    let root = std::env::var_os(kind)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home_folder(kind, fallback))
        .ok_or(Error::Storage)?;
    if !root.is_absolute() {
        return Err(Error::Storage);
    }
    Ok(root.join("wtype-voice").join(file))
}
#[cfg(unix)]
fn home_folder(_kind: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os("HOME").map(|p| PathBuf::from(p).join(fallback))
}
/// Windows keeps settings in AppData\Roaming and large data in AppData\Local.
#[cfg(windows)]
fn home_folder(kind: &str, _fallback: &str) -> Option<PathBuf> {
    let name = if kind == "XDG_CONFIG_HOME" {
        "APPDATA"
    } else {
        "LOCALAPPDATA"
    };
    std::env::var_os(name).map(PathBuf::from)
}
/// The app has been called Notype and Typeslip. Move that folder to the current
/// name, once, so settings, notes and statistics come along.
pub fn adopt_old_folder(root: &Path) -> bool {
    let new = root.join("wtype-voice");
    let moved = !new.exists()
        && ["typeslip", "notype"].iter().any(|old| {
            let old = root.join(old);
            old.is_dir() && fs::rename(old, &new).is_ok()
        });
    if moved {
        // Permission to type was granted to the old name and cannot be reused.
        let _ = fs::remove_file(new.join("typing.token"));
    }
    moved
}
/// [`adopt_old_folder`] for the settings and data folders.
pub fn adopt_old_data() {
    for (kind, fallback) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_DATA_HOME", ".local/share"),
    ] {
        if let Ok(path) = app_path(kind, fallback, "any") {
            if let Some(root) = path.parent().and_then(Path::parent) {
                adopt_old_folder(root);
            }
        }
    }
}
pub fn atomic_save(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or(Error::Storage)?;
    private_folder(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| Error::Storage)?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| Error::Storage)?;
    temp.persist(path).map_err(|_| Error::Storage)?;
    // Make the rename itself durable. Windows cannot open a folder this way.
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|f| f.sync_all())
        .map_err(|_| Error::Storage)?;
    Ok(())
}
#[cfg(unix)]
fn private_folder(folder: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(|_| Error::Storage)?;
    let meta = fs::symlink_metadata(folder).map_err(|_| Error::Storage)?;
    if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::Invalid(
            "Wtype's data directory must be private (mode 0700).",
        ));
    }
    Ok(())
}
/// Folders under AppData are private to their user already.
#[cfg(windows)]
fn private_folder(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).map_err(|_| Error::Storage)
}
pub fn vocabulary(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    for term in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if !result.iter().any(|s: &String| s.eq_ignore_ascii_case(term)) {
            result.push(term.to_owned());
        }
    }
    result
}
