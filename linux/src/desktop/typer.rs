//! Delivers finished text to the focused application on Windows and macOS, with
//! the interface of the Linux module.

use arboard::Clipboard;
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

/// Editing highlighted text by voice is only on Linux so far.
pub const CAN_EDIT_SELECTION: bool = false;

#[cfg(target_os = "macos")]
const PASTE_MODIFIER: Key = Key::Meta;
#[cfg(windows)]
const PASTE_MODIFIER: Key = Key::Control;
/// The physical V key, whatever the keyboard layout calls it.
#[cfg(target_os = "macos")]
const V: Key = Key::Other(9);
#[cfg(windows)]
const V: Key = Key::Other(0x56);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Put the text on the clipboard and press the paste keys.
    Paste,
    /// Type the characters, leaving the clipboard alone.
    Type,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting = 0,
    Ready = 1,
    Unavailable = 2,
}

/// The system itself sends the keys; there is nothing to install.
pub struct Tool;
impl Tool {
    pub fn available() -> Option<Self> {
        Some(Self)
    }
}

struct Request {
    text: String,
    enter: bool,
    method: Method,
    done: mpsc::Sender<bool>,
}

pub struct Typer {
    requests: mpsc::Sender<Request>,
    state: Arc<AtomicU8>,
}
impl Typer {
    /// macOS asks for Accessibility permission the first time.
    pub fn start(_token_path: PathBuf) -> Self {
        let (requests, inbox) = mpsc::channel::<Request>();
        let state = Arc::new(AtomicU8::new(State::Connecting as u8));
        let shared = state.clone();
        std::thread::spawn(move || {
            let Ok(mut keys) = Enigo::new(&Settings::default()) else {
                shared.store(State::Unavailable as u8, Ordering::Release);
                return;
            };
            shared.store(State::Ready as u8, Ordering::Release);
            for request in inbox {
                let sent = deliver(&mut keys, &request);
                let _ = request.done.send(sent);
            }
        });
        Self { requests, state }
    }
    pub fn state(&self) -> State {
        match self.state.load(Ordering::Acquire) {
            0 => State::Connecting,
            1 => State::Ready,
            _ => State::Unavailable,
        }
    }
    /// Returns a handle that blocks until the keys are sent. `false` means the
    /// text was not delivered.
    pub fn sender(&self) -> Option<impl FnOnce(String, bool, Method) -> bool + Send + 'static> {
        if self.state() != State::Ready {
            return None;
        }
        let requests = self.requests.clone();
        Some(move |text, enter, method| {
            let (done, result) = mpsc::channel();
            requests
                .send(Request {
                    text,
                    enter,
                    method,
                    done,
                })
                .is_ok()
                && result
                    .recv_timeout(Duration::from_secs(30))
                    .unwrap_or(false)
        })
    }
}

fn chord(keys: &mut Enigo, modifier: Key, key: Key) -> bool {
    let held = keys.key(modifier, Direction::Press).is_ok();
    let tapped = keys.key(key, Direction::Click).is_ok();
    keys.key(modifier, Direction::Release).is_ok() && held && tapped
}

fn type_text(keys: &mut Enigo, text: &str) -> bool {
    text.split('\n').enumerate().all(|(line, words)| {
        // Plain Return would send chat messages half written.
        (line == 0 || chord(keys, Key::Shift, Key::Return))
            && (words.is_empty() || keys.text(words).is_ok())
    })
}

#[derive(PartialEq, Eq)]
enum Previous {
    Nothing,
    Text(String),
    /// Images, files and other content that is not put back.
    Other,
}
fn previous_clipboard() -> Previous {
    let Ok(mut clipboard) = Clipboard::new() else {
        return Previous::Nothing;
    };
    if clipboard.get().file_list().is_ok() || clipboard.get_image().is_ok() {
        Previous::Other
    } else {
        clipboard
            .get_text()
            .map_or(Previous::Nothing, Previous::Text)
    }
}

fn deliver(keys: &mut Enigo, request: &Request) -> bool {
    // Let the user's fingers leave the dictation shortcut.
    std::thread::sleep(Duration::from_millis(150));
    for modifier in [Key::Control, Key::Alt, Key::Shift] {
        let _ = keys.key(modifier, Direction::Release);
    }
    let mut ok = true;
    if !request.text.is_empty() {
        let previous = match request.method {
            Method::Paste => previous_clipboard(),
            Method::Type => Previous::Nothing,
        };
        // Typing instead preserves an image or file held on the clipboard.
        let paste = request.method == Method::Paste
            && previous != Previous::Other
            && set_clipboard(&request.text);
        if paste {
            std::thread::sleep(Duration::from_millis(40));
            ok = chord(keys, PASTE_MODIFIER, V);
            if let Previous::Text(previous) = previous {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    set_clipboard(&previous);
                });
            }
        } else {
            ok = type_text(keys, &request.text);
        }
    }
    if ok && request.enter {
        std::thread::sleep(Duration::from_millis(60));
        ok = keys.key(Key::Return, Direction::Click).is_ok();
    }
    ok
}

/// Is a program of this name on the search path?
pub fn installed(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            dir.join(program)
                .with_extension(std::env::consts::EXE_EXTENSION)
                .is_file()
        })
    })
}

pub fn highlighted_text() -> Option<String> {
    None
}

pub fn set_clipboard(text: &str) -> bool {
    Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text))
        .is_ok()
}
