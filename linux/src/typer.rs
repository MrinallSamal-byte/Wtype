//! Delivers finished text to whichever application has focus, using a virtual
//! keyboard from the desktop's RemoteDesktop portal. The desktop asks the user
//! once; the returned restore token skips the question on later launches.

use crate::{config::atomic_save, portal};
use futures_util::StreamExt;
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc as queue;
use zbus::{
    wire::{OwnedObjectPath, OwnedVariant, Variant},
    Connection, Proxy,
};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const KEYBOARD: u32 = 1;
const PERSIST_UNTIL_REVOKED: u32 = 2;
const APPROVAL: Duration = Duration::from_secs(120);

const SHIFT: i32 = 0xffe1;
const CONTROL: i32 = 0xffe3;
const ALT: i32 = 0xffe9;
const INSERT: i32 = 0xff63;
const RETURN: i32 = 0xff0d;
const TAB: i32 = 0xff09;

/// Editing highlighted text by voice needs the X selection that xclip reads.
pub const CAN_EDIT_SELECTION: bool = true;

type Dict = HashMap<String, OwnedVariant>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Put the text on the clipboard and press Shift+Insert.
    Paste,
    /// Send one key press per character, leaving the clipboard alone.
    Type,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Connecting = 0,
    Ready = 1,
    Unavailable = 2,
}

pub fn keysym(c: char) -> i32 {
    match c {
        '\n' => RETURN,
        '\t' => TAB,
        ' '..='~' | '\u{a0}'..='\u{ff}' => c as i32,
        _ => 0x0100_0000 + c as i32,
    }
}

struct Request {
    text: String,
    enter: bool,
    method: Method,
    done: mpsc::Sender<bool>,
}

pub struct Typer {
    requests: queue::UnboundedSender<Request>,
    state: Arc<AtomicU8>,
}
impl Typer {
    /// Connects in the background, showing the desktop's permission dialog if
    /// there is no valid restore token at `token_path`.
    pub fn start(token_path: PathBuf) -> Self {
        let (requests, mut inbox) = queue::unbounded_channel::<Request>();
        let state = Arc::new(AtomicU8::new(State::Connecting as u8));
        let shared = state.clone();
        let tool = Tool::available();
        std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                shared.store(State::Unavailable as u8, Ordering::Release);
                return;
            };
            runtime.block_on(async {
                if let Some(tool) = tool {
                    shared.store(State::Ready as u8, Ordering::Release);
                    while let Some(request) = inbox.recv().await {
                        let sent = deliver_with_tool(tool, &request).await;
                        let _ = request.done.send(sent);
                    }
                    return;
                }
                let session = tokio::time::timeout(APPROVAL, Session::open(&token_path)).await;
                let Ok(Ok(session)) = session else {
                    shared.store(State::Unavailable as u8, Ordering::Release);
                    return;
                };
                let Ok(mut closed) = session.closed().await else {
                    shared.store(State::Unavailable as u8, Ordering::Release);
                    return;
                };
                shared.store(State::Ready as u8, Ordering::Release);
                loop {
                    tokio::select! {
                        request = inbox.recv() => {
                            let Some(request) = request else { break };
                            let sent = session.deliver(&request).await;
                            let _ = request.done.send(sent);
                        }
                        _ = closed.next() => break,
                    }
                }
                shared.store(State::Unavailable as u8, Ordering::Release);
                let _ = session.connection.close().await;
            });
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

struct Session {
    connection: Connection,
    handle: OwnedObjectPath,
}

fn value<'a, T>(v: T) -> Option<OwnedVariant>
where
    Variant<'a>: From<T>,
{
    Variant::from(v).try_to_owned().ok()
}

impl Session {
    async fn open(token_path: &Path) -> zbus::Result<Self> {
        let failed = || zbus::Error::Failure("remote input unavailable".into());
        let connection = Connection::session().await?;
        // Without an installed desktop entry the desktop cannot name Wtype, but
        // it can still ask for permission.
        let _ = portal::register_host(&connection).await;
        let sender = connection
            .unique_name()
            .ok_or_else(failed)?
            .trim_start_matches(':')
            .replace('.', "_");

        let mut options = Dict::new();
        options.insert(
            "session_handle_token".into(),
            value("wtype_typing").ok_or_else(failed)?,
        );
        let created = request(&connection, &sender, "create", options, |p, options| {
            Box::pin(async move { p.call("CreateSession", &(options,)).await })
        })
        .await?;
        let handle = created
            .get("session_handle")
            .and_then(|v| <&str>::try_from(v).ok())
            .and_then(|s| OwnedObjectPath::try_from(s).ok())
            .ok_or_else(failed)?;

        let mut options = Dict::from([
            ("types".into(), value(KEYBOARD).ok_or_else(failed)?),
            (
                "persist_mode".into(),
                value(PERSIST_UNTIL_REVOKED).ok_or_else(failed)?,
            ),
        ]);
        if let Some(token) = read_token(token_path) {
            options.insert("restore_token".into(), value(token).ok_or_else(failed)?);
        }
        let session = handle.clone();
        request(&connection, &sender, "select", options, |p, options| {
            Box::pin(async move { p.call("SelectDevices", &(session, options)).await })
        })
        .await?;

        let session = handle.clone();
        let started = request(&connection, &sender, "start", Dict::new(), |p, options| {
            Box::pin(async move { p.call("Start", &(session, "", options)).await })
        })
        .await?;
        let devices = started
            .get("devices")
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        if devices & KEYBOARD == 0 {
            return Err(failed());
        }
        // The token works once; keep the replacement for next time.
        if let Some(token) = started
            .get("restore_token")
            .and_then(|v| <&str>::try_from(v).ok())
        {
            let _ = atomic_save(token_path, token.as_bytes());
        }
        Ok(Self { connection, handle })
    }

    async fn closed(&self) -> zbus::Result<zbus::proxy::SignalStream<'static>> {
        Proxy::new_owned(
            self.connection.clone(),
            DEST,
            self.handle.to_string(),
            "org.freedesktop.portal.Session",
        )
        .await?
        .receive_signal("Closed")
        .await
    }

    async fn key(&self, keysym: i32, pressed: bool) -> bool {
        self.connection
            .call_method(
                Some(DEST),
                PATH,
                Some(INTERFACE),
                "NotifyKeyboardKeysym",
                &(&self.handle, Dict::new(), keysym, u32::from(pressed)),
            )
            .await
            .is_ok()
    }
    async fn tap(&self, keysym: i32) -> bool {
        let down = self.key(keysym, true).await;
        self.key(keysym, false).await && down
    }
    async fn chord(&self, modifier: i32, key: i32) -> bool {
        let held = self.key(modifier, true).await;
        let tapped = self.tap(key).await;
        self.key(modifier, false).await && held && tapped
    }

    async fn deliver(&self, request: &Request) -> bool {
        // Let the user's fingers leave the dictation shortcut, and clear any
        // modifier the desktop may still consider pressed.
        tokio::time::sleep(Duration::from_millis(90)).await;
        for modifier in [CONTROL, ALT, SHIFT] {
            self.key(modifier, false).await;
        }
        let mut ok = true;
        if !request.text.is_empty() {
            // Typing never touches the clipboard, so it is only read for pasting.
            let previous = match request.method {
                Method::Paste => previous_clipboard(),
                Method::Type => Previous::Nothing,
            };
            // Typing instead preserves an image or file held on the clipboard.
            let paste = request.method == Method::Paste
                && previous != Previous::Other
                && set_clipboard(&request.text);
            if paste {
                tokio::time::sleep(Duration::from_millis(40)).await;
                ok = self.chord(SHIFT, INSERT).await;
                if let Previous::Text(previous) = previous {
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                        set_clipboard(&previous);
                    });
                }
            } else {
                for c in request.text.chars() {
                    ok = if c == '\n' {
                        // Plain Return would send chat messages half written.
                        self.chord(SHIFT, RETURN).await
                    } else {
                        self.tap(keysym(c)).await
                    };
                    if !ok {
                        break;
                    }
                }
            }
        }
        if ok && request.enter {
            tokio::time::sleep(Duration::from_millis(60)).await;
            ok = self.tap(RETURN).await;
        }
        ok
    }
}

type Call =
    std::pin::Pin<Box<dyn std::future::Future<Output = zbus::Result<OwnedObjectPath>> + Send>>;

/// Perform one portal request and wait for its Response signal.
async fn request(
    connection: &Connection,
    sender: &str,
    token: &str,
    mut options: Dict,
    call: impl FnOnce(Proxy<'static>, Dict) -> Call,
) -> zbus::Result<Dict> {
    let failed = || zbus::Error::Failure("remote input unavailable".into());
    let token = format!("typing_{token}");
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    // Subscribe before calling so a fast response cannot be missed.
    let listener = Proxy::new_owned(
        connection.clone(),
        DEST,
        path,
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = listener.receive_signal("Response").await?;
    options.insert(
        "handle_token".into(),
        value(token.as_str()).ok_or_else(failed)?,
    );
    let portal = Proxy::new_owned(connection.clone(), DEST, PATH, INTERFACE).await?;
    call(portal, options).await?;
    let message = responses.next().await.ok_or_else(failed)?;
    let (code, results): (u32, Dict) = message.body().deserialize()?;
    if code != 0 {
        return Err(failed());
    }
    Ok(results)
}

fn read_token(path: &Path) -> Option<String> {
    let bytes = crate::config::read_bounded(std::fs::File::open(path).ok()?, 4096).ok()?;
    String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
}

/// Keyboard tools for desktops without the RemoteDesktop portal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Any X11 session.
    Xdotool,
    /// Sway, Hyprland and other wlroots compositors.
    Wtype,
}
impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Xdotool => "xdotool",
            Self::Wtype => "wtype",
        }
    }
    /// Which tool suits a session of this kind, if any.
    pub fn suited(session_type: &str, desktop: &str) -> Option<Self> {
        let desktop = desktop.to_ascii_lowercase();
        match session_type {
            "x11" => Some(Self::Xdotool),
            // GNOME and KDE ignore wtype and offer the portal instead.
            "wayland" if !desktop.contains("gnome") && !desktop.contains("kde") => {
                Some(Self::Wtype)
            }
            _ => None,
        }
    }
    /// The tool for this session, when it is installed.
    pub fn available() -> Option<Self> {
        let read = |name| std::env::var(name).unwrap_or_default();
        let tool = Self::suited(&read("XDG_SESSION_TYPE"), &read("XDG_CURRENT_DESKTOP"))?;
        installed(tool.name()).then_some(tool)
    }
    fn run(self, args: &[&str]) -> bool {
        Command::new(self.name())
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
    fn paste(self) -> bool {
        match self {
            Self::Xdotool => self.run(&["key", "--clearmodifiers", "shift+Insert"]),
            Self::Wtype => self.run(&["-M", "shift", "-k", "Insert", "-m", "shift"]),
        }
    }
    fn enter(self) -> bool {
        match self {
            Self::Xdotool => self.run(&["key", "--clearmodifiers", "Return"]),
            Self::Wtype => self.run(&["-k", "Return"]),
        }
    }
    /// Type text; line breaks are Shift+Return so chats are not sent early.
    fn type_text(self, text: &str) -> bool {
        text.split('\n').enumerate().all(|(index, line)| {
            let broken = index == 0
                || match self {
                    Self::Xdotool => self.run(&["key", "--clearmodifiers", "shift+Return"]),
                    Self::Wtype => self.run(&["-M", "shift", "-k", "Return", "-m", "shift"]),
                };
            broken
                && (line.is_empty()
                    || match self {
                        Self::Xdotool => {
                            self.run(&["type", "--clearmodifiers", "--delay", "2", "--", line])
                        }
                        Self::Wtype => self.run(&["--", line]),
                    })
        })
    }
}

/// Is a program of this name on the search path?
pub fn installed(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

async fn deliver_with_tool(tool: Tool, request: &Request) -> bool {
    // Let the keys that asked for this be released first.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut ok = true;
    if !request.text.is_empty() {
        let previous = match request.method {
            Method::Paste => previous_clipboard(),
            Method::Type => Previous::Nothing,
        };
        let paste = request.method == Method::Paste
            && previous != Previous::Other
            && set_clipboard(&request.text);
        if paste {
            tokio::time::sleep(Duration::from_millis(40)).await;
            ok = tool.paste();
            if let Previous::Text(previous) = previous {
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                    set_clipboard(&previous);
                });
            }
        } else {
            ok = tool.type_text(&request.text);
        }
    }
    if ok && request.enter {
        tokio::time::sleep(Duration::from_millis(60)).await;
        ok = tool.enter();
    }
    ok
}

#[derive(PartialEq, Eq)]
enum Previous {
    Nothing,
    Text(String),
    /// Images, files and other content that cannot be put back.
    Other,
}

/// The text highlighted in another app, as far as the desktop shares it.
pub fn highlighted_text() -> Option<String> {
    xclip_output("primary", "UTF8_STRING")
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|text| !text.trim().is_empty())
}

fn xclip_output(selection: &str, target: &str) -> Option<Vec<u8>> {
    let mut child = Command::new("xclip")
        .args(["-selection", selection, "-out", "-target", target])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = (&mut stdout).take(200_000).read_to_end(&mut bytes);
        bytes
    });
    // An unresponsive clipboard owner must not stall dictation.
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().ok()?;
                return status.success().then_some(bytes);
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn previous_clipboard() -> Previous {
    let Some(targets) = xclip_output("clipboard", "TARGETS") else {
        return Previous::Nothing;
    };
    let targets = String::from_utf8_lossy(&targets).into_owned();
    if targets.lines().any(|t| t == "UTF8_STRING") {
        xclip_output("clipboard", "UTF8_STRING")
            .and_then(|b| String::from_utf8(b).ok())
            .map_or(Previous::Other, Previous::Text)
    } else if targets
        .lines()
        .any(|t| t.starts_with("image/") || t == "text/uri-list")
    {
        Previous::Other
    } else {
        Previous::Nothing
    }
}

/// Offer the text on both selections, since terminals differ in which one
/// Shift+Insert reads.
pub fn set_clipboard(text: &str) -> bool {
    ["primary", "clipboard"].into_iter().all(|selection| {
        let Ok(mut child) = Command::new("xclip")
            .args(["-selection", selection, "-in"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        let written = child
            .stdin
            .take()
            .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
        written && child.wait().is_ok_and(|status| status.success())
    })
}
