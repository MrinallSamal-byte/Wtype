mod carriage;
mod keys;
mod paper;
mod style;
mod views;

use carriage::Mood;
use gtk::{glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use wtype_voice::{
    audio::Tap,
    audio_dsp,
    capture::Capture,
    config::{app_path, atomic_save, is_loopback, read_bounded, vocabulary, Config},
    credentials, engine,
    history::History,
    insertion::{Delivery, Integration, Ticket},
    live, media,
    pipeline::{self, Outcome},
    polish::{self, Snippet},
    portal,
    provider::{self, HttpProvider},
    recording::{Hearing, Lifecycle, Phase, Quiet, Watchdog},
    security,
    shortcuts::{key_names, Action, Event, Extra, Session},
    stats::Stats,
    tray,
    typer::{self, Method, Tool, Typer},
    Error, Result,
};

use crate::overlay::{Bar, Command};

/// A hold shorter than this is a tap, which switches to hands-free.
const TAP: Duration = Duration::from_millis(350);
/// How long without dictation before the speech model is released.
const IDLE: Duration = Duration::from_secs(600);
const NOTES_LIMIT: usize = 1_048_576;
/// A cancelled recording is held in memory this long in case it was a mistake.
const UNDO: Duration = Duration::from_secs(60);
/// Warn this long before a recording reaches its limit.
const LAST_MINUTE: Duration = Duration::from_secs(60);
/// Cloud uploads have a size limit; on-device dictation can run much longer.
const CLOUD_SECONDS: u64 = 120;
const LOCAL_SECONDS: u64 = 600;

struct State {
    config: Config,
    config_path: PathBuf,
    history_path: PathBuf,
    stats_path: PathBuf,
    token_path: PathBuf,
    history: History,
    history_broken: bool,
    stats: Stats,
    lifecycle: Lifecycle,
    recorder: Option<Capture>,
    tap: Option<Box<dyn Fn() -> Option<Tap>>>,
    live: Option<live::Session>,
    engine: Option<(PathBuf, engine::Handle)>,
    in_flight: bool,
    cancelled: Option<Arc<AtomicBool>>,
    saving: bool,
    portal_generation: u64,
    portal_stop: Option<tokio::sync::oneshot::Sender<()>>,
    bindings: Option<portal::Bindings>,
    shortcuts: Session,
    started: Instant,
    pressed: Instant,
    watchdog: Watchdog,
    capture_ready: bool,
    hearing: Hearing,
    quiet: Quiet,
    /// Seconds shown on the hands-free countdown.
    countdown: Option<u8>,
    /// The last text dictated, so it can be pasted again. Never written to disk.
    last: Option<String>,
    /// Audio of a cancelled recording and when it was cancelled.
    cancelled_audio: Option<(Instant, Vec<u8>)>,
    warned_full: bool,
    /// Text highlighted elsewhere that the next recording is about.
    command: Option<String>,
    /// That recording's result goes back over the highlight.
    replacing: bool,
    /// When the speech model was last wanted.
    used: Instant,
    /// The model was released to free memory and returns with the next dictation.
    resting: bool,
    selected: Option<String>,
    context: String,
    insertion: Option<Integration>,
    ticket: Option<Ticket>,
    typer: Option<Typer>,
    bar: Bar,
}

enum Delivered {
    /// Nothing could put it on the clipboard.
    NoClipboard,
    Nothing,
    Typed,
    Inserted,
    Copied,
    /// Left in Wtype: dictated here, or needs review.
    Kept,
    Unconfirmed,
}
struct Finished {
    /// The result replaces highlighted text; its words were not spoken.
    edited: bool,
    outcome: Outcome,
    delivered: Delivered,
    wait: Duration,
    speaking_seconds: f64,
}
/// Sound that is transcribed after the fact.
enum Source {
    File(PathBuf),
    Cancelled(Vec<u8>),
}
enum Message {
    Devices(Result<Vec<String>>),
    Partial(u64, String),
    Processing(u64),
    Done(u64, Result<Box<Finished>>),
    Saved(Result<Box<Config>>),
    KeysDeleted(Result<()>),
    Shortcut(u64, portal::Notice),
    Tray(tray::Action),
    TrayAvailable(bool),
    ModelFolder(String),
    /// The model Ollama offers, or why it cannot be used.
    Ollama(std::result::Result<String, &'static str>),
    OpenFile(PathBuf),
    /// Words so far from a file, and the share of it done.
    Reading(u64, String, f32),
    /// The text of a file, and whether the file was too long to finish.
    Read(u64, Result<(String, bool)>, bool),
}

struct App {
    app: gtk::Application,
    ui: views::Ui,
    state: RefCell<State>,
    tx: mpsc::Sender<Message>,
    pending_save: Cell<Option<Instant>>,
    pending_notes: Cell<Option<Instant>>,
    /// Unset when the saved note could not be read, so it is never overwritten.
    notes_path: Option<PathBuf>,
    background: RefCell<Option<gtk::gio::ApplicationHoldGuard>>,
    tray_stop: RefCell<Option<tokio::sync::oneshot::Sender<()>>>,
}

fn today() -> i64 {
    glib::DateTime::now_local()
        .map(|d| (d.to_unix() + d.utc_offset().as_seconds()).div_euclid(86_400))
        .unwrap_or_default()
}
fn clock(timestamp: u64) -> String {
    i64::try_from(timestamp)
        .ok()
        .and_then(|t| glib::DateTime::from_unix_local(t).ok())
        .and_then(|d| d.format("%e %b · %H:%M").ok())
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}
fn autostart_path() -> Option<PathBuf> {
    // app_path yields <config>/wtype-voice/<file>; autostart sits beside wtype-voice.
    let inside = app_path("XDG_CONFIG_HOME", ".config", "any").ok()?;
    Some(
        inside
            .parent()?
            .parent()?
            .join("autostart/app.wtype.linux.desktop"),
    )
}
/// The saved note, an empty one if there is none yet, or `None` if a file is
/// there that cannot be read.
fn load_notes(path: &std::path::Path) -> Option<String> {
    match std::fs::File::open(path) {
        Ok(file) => String::from_utf8(read_bounded(file, NOTES_LIMIT).ok()?).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}
fn set_autostart(enabled: bool) -> Result<()> {
    let path = autostart_path().ok_or(Error::Storage)?;
    if !enabled {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Storage),
            _ => Ok(()),
        };
    }
    let binary = std::env::current_exe().map_err(|_| Error::Storage)?;
    let quoted = binary.to_str().ok_or(Error::Storage)?;
    if quoted.contains(['"', '\n', '\\', '$', '`', '%']) {
        return Err(Error::Invalid(
            "Wtype's folder name cannot be used at login.",
        ));
    }
    std::fs::create_dir_all(path.parent().ok_or(Error::Storage)?)
        .and_then(|_| {
            std::fs::write(
                &path,
                format!("[Desktop Entry]\nType=Application\nName=Wtype\nExec=\"{quoted}\" --background\nIcon=app.wtype.linux\nX-GNOME-Autostart-enabled=true\n"),
            )
        })
        .map_err(|_| Error::Storage)
}

fn banner(app: &gtk::Application, title: &str, body: &str, recording: bool) {
    let notification = gtk::gio::Notification::new(title);
    notification.set_body(Some(body));
    notification.set_default_action("app.show-result");
    if recording {
        notification.set_priority(gtk::gio::NotificationPriority::High);
        notification.add_button("Stop & transcribe", "app.stop-recording");
        notification.add_button("Cancel", "app.cancel-recording");
    }
    app.send_notification(Some("dictation"), &notification);
}

fn fatal(app: &gtk::Application, message: &str) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Wtype — Startup error")
        .default_width(440)
        .default_height(180)
        .build();
    let text = gtk::Label::new(Some(message));
    text.set_wrap(true);
    text.set_margin_top(24);
    text.set_margin_bottom(24);
    text.set_margin_start(24);
    text.set_margin_end(24);
    window.set_child(Some(&text));
    window.present();
}

pub fn build(app: &gtk::Application, background: bool) {
    let paths = (|| {
        Ok::<_, Error>((
            app_path("XDG_CONFIG_HOME", ".config", "settings.json")?,
            app_path("XDG_DATA_HOME", ".local/share", "history.json")?,
            app_path("XDG_DATA_HOME", ".local/share", "stats.json")?,
            app_path("XDG_DATA_HOME", ".local/share", "typing.token")?,
        ))
    })();
    let (config_path, history_path, stats_path, token_path) = match paths {
        Ok(p) => p,
        Err(e) => return fatal(app, &e.to_string()),
    };
    let mut config = match Config::load(&config_path) {
        Ok(c) => c,
        Err(e) => return fatal(app, &e.to_string()),
    };
    let (history, history_broken) = match History::load(&history_path) {
        Ok(h) => (h, false),
        Err(_) => (History::default(), true),
    };
    if history_broken {
        config.save_history = false;
    }
    let (notes, notes_path) = match app_path("XDG_DATA_HOME", ".local/share", "notes.txt") {
        Ok(path) => match load_notes(&path) {
            Some(text) => (text, Some(path)),
            None => (String::new(), None),
        },
        Err(_) => (String::new(), None),
    };
    let local_ready = config.engine == "local"
        && engine::model_dir(&config.model_dir).is_ok_and(|d| engine::model_present(&d));
    // On-device dictation needs no setup at all.
    if local_ready && !config.setup_complete {
        config.setup_complete = true;
        let _ = config.save(&config_path);
    }
    style::install();
    let (tx, rx) = mpsc::channel();
    let (click_tx, clicks) = mpsc::channel();
    let ui = views::build(app, &config);
    ui.history_opt
        .set_active(config.save_history && !history_broken);
    ui.history_opt.set_sensitive(!history_broken);
    ui.autostart
        .set_active(autostart_path().is_some_and(|p| p.exists()));

    let this = Rc::new(App {
        app: app.clone(),
        ui,
        state: RefCell::new(State {
            insertion: config.automatic_insertion.then(Integration::start),
            stats: Stats::load(&stats_path),
            config,
            config_path,
            history_path,
            stats_path,
            token_path,
            history,
            history_broken,
            lifecycle: Lifecycle::default(),
            recorder: None,
            tap: None,
            live: None,
            engine: None,
            in_flight: false,
            cancelled: None,
            saving: false,
            portal_generation: 0,
            portal_stop: None,
            bindings: None,
            shortcuts: Session::default(),
            started: Instant::now(),
            pressed: Instant::now(),
            watchdog: Watchdog::default(),
            capture_ready: false,
            hearing: Hearing::default(),
            quiet: Quiet::default(),
            countdown: None,
            last: None,
            cancelled_audio: None,
            warned_full: false,
            command: None,
            replacing: false,
            used: Instant::now(),
            resting: false,
            selected: None,
            context: String::new(),
            ticket: None,
            typer: None,
            bar: Bar::new(click_tx),
        }),
        tx,
        pending_save: Cell::new(None),
        pending_notes: Cell::new(None),
        notes_path,
        background: RefCell::new(None),
        tray_stop: RefCell::new(None),
    });
    this.status(if history_broken {
        "History could not be loaded. Existing data has not been changed; repair it before enabling history."
    } else {
        "Ready."
    });
    this.ui.notes.buffer().set_text(&notes);
    if this.notes_path.is_none() {
        this.ui.notes.set_editable(false);
        this.ui.notes_live.set_text(
            "Your saved note could not be read, so this page is locked to leave it untouched.",
        );
    }
    this.load_engine();
    this.connect();
    this.refresh_history();
    this.refresh_snippets();
    this.refresh_stats();
    this.refresh_setup();

    if background || this.state.borrow().config.run_in_background {
        *this.background.borrow_mut() = Some(app.hold());
    }
    if !background {
        this.ui.window.present();
    }
    {
        let mut s = this.state.borrow_mut();
        if s.config.floating_bar {
            s.bar.warm();
        }
        // Permissions granted before are restored without asking again.
        if s.config.delivery != "copy" && (s.token_path.exists() || Tool::available().is_some()) {
            s.typer = Some(Typer::start(s.token_path.clone()));
        }
    }
    if this.state.borrow().config.shortcuts_enabled {
        this.start_shortcuts();
    }

    let tray_tx = this.tx.clone();
    let ready_tx = this.tx.clone();
    *this.tray_stop.borrow_mut() = Some(tray::start(
        move |action| {
            let _ = tray_tx.send(Message::Tray(action));
        },
        move |ready| {
            let _ = ready_tx.send(Message::TrayAvailable(ready));
        },
    ));

    let weak = this.ui.window.downgrade();
    let mut ticks = 0u32;
    glib::timeout_add_local(Duration::from_millis(33), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        while let Ok(message) = rx.try_recv() {
            this.receive(message);
        }
        while let Ok(click) = clicks.try_recv() {
            match click.as_str() {
                "stop" if this.phase() == Phase::Recording => this.toggle_recording(),
                "cancel" => this.cancel("Recording cancelled."),
                _ => {}
            }
        }
        this.tick();
        ticks = ticks.wrapping_add(1);
        if ticks.is_multiple_of(15) {
            let dictate = if this.phase() == Phase::Recording {
                "Finish"
            } else {
                "Dictate"
            };
            if this.ui.notes_dictate.label().as_deref() != Some(dictate) {
                this.ui.notes_dictate.set_label(dictate);
            }
            if this
                .pending_notes
                .get()
                .is_some_and(|at| at.elapsed() >= Duration::from_secs(1))
            {
                this.save_notes();
            }
            this.rest_when_idle();
            this.forget_cancelled();
            this.refresh_setup();
        }
        if this
            .pending_save
            .get()
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(600))
        {
            this.autosave();
        }
        glib::ControlFlow::Continue
    });
}

impl App {
    fn status(&self, text: &str) {
        self.ui.status.set_text(text);
    }
    fn phase(&self) -> Phase {
        self.state.borrow().lifecycle.phase
    }
    fn bar(&self, command: Command) {
        let mut s = self.state.borrow_mut();
        if s.config.floating_bar {
            s.bar.send(&command);
        }
    }
    fn banner(&self, title: &str, body: &str, recording: bool) {
        let wanted = {
            let s = self.state.borrow();
            // The floating bar needs an X display; without one, use banners.
            s.config.recording_popup
                && (!s.config.floating_bar || std::env::var_os("DISPLAY").is_none())
        };
        if wanted {
            banner(&self.app, title, body, recording);
        }
    }

    /// Release the speech model once nobody has dictated for a while.
    fn rest_when_idle(&self) {
        let mut s = self.state.borrow_mut();
        let busy = s.lifecycle.phase != Phase::Idle || s.in_flight;
        let loading = s
            .engine
            .as_ref()
            .is_some_and(|(_, engine)| engine.status().is_none());
        if busy || loading {
            s.used = Instant::now();
        } else if s.config.free_memory_when_idle && s.used.elapsed() >= IDLE && s.engine.is_some() {
            s.engine = None;
            s.resting = true;
        }
    }

    fn load_engine(&self) {
        let mut s = self.state.borrow_mut();
        s.resting = false;
        s.used = Instant::now();
        if s.config.engine != "local" {
            s.engine = None;
            return;
        }
        let Ok(dir) = engine::model_dir(&s.config.model_dir) else {
            return;
        };
        if s.engine.as_ref().is_some_and(|(d, _)| *d == dir) {
            return;
        }
        s.engine = engine::model_present(&dir).then(|| (dir.clone(), engine::Handle::start(dir)));
    }

    fn toggle_recording(&self) {
        match self.phase() {
            Phase::Idle => self.start_recording(),
            Phase::Recording => self.stop_recording(),
            _ => {}
        }
    }

    fn start_recording(&self) {
        let highlighted = self.state.borrow_mut().command.take();
        let replacing = highlighted.is_some();
        let selection = highlighted.unwrap_or_else(|| views::contents(&self.ui.selected));
        let context = views::contents(&self.ui.context);
        let fail = |message: &str| {
            self.state.borrow_mut().shortcuts.reset();
            self.status(message);
            self.bar(Command::Error {
                message: message.into(),
            });
        };
        {
            let s = self.state.borrow();
            if s.in_flight || s.saving || s.lifecycle.phase != Phase::Idle {
                return;
            }
        }
        if selection.len() > 32000 || context.len() > 8000 {
            return fail("Edit source or context exceeds its limit.");
        }
        self.load_engine();
        {
            // The desktop can end a typing session, for example on screen lock.
            let mut s = self.state.borrow_mut();
            let lost = s
                .typer
                .as_ref()
                .is_some_and(|t| t.state() == typer::State::Unavailable);
            if lost && s.config.delivery != "copy" && s.token_path.exists() {
                s.typer = Some(Typer::start(s.token_path.clone()));
            }
        }
        {
            let s = self.state.borrow();
            if s.config.engine == "local" && s.engine.is_none() {
                drop(s);
                return fail("Speech model not found. Choose its folder on the home page.");
            }
            if !s.config.setup_complete && s.config.engine != "local" {
                drop(s);
                return fail("Save provider settings before recording.");
            }
        }
        let microphone = self.state.borrow().config.microphone.clone();
        let recorder = match Capture::start(&microphone) {
            Ok(recorder) => recorder,
            Err(e) => return fail(&e.to_string()),
        };
        let generation;
        {
            let mut s = self.state.borrow_mut();
            let Some(id) = s.lifecycle.start() else {
                return;
            };
            generation = id;
            s.tap = Some(Box::new(recorder.tap()));
            s.live = match &s.engine {
                Some((_, engine)) => {
                    let tx = self.tx.clone();
                    Some(live::Session::start(
                        engine.clone(),
                        recorder.tap(),
                        move |text| {
                            let _ = tx.send(Message::Partial(generation, text));
                        },
                    ))
                }
                None => None,
            };
            s.recorder = Some(recorder);
            s.started = Instant::now();
            s.watchdog = Watchdog::default();
            s.capture_ready = false;
            s.hearing = Hearing::default();
            s.quiet = Quiet::default();
            s.countdown = None;
            s.warned_full = false;
            s.replacing = replacing;
            s.cancelled_audio = None;
            s.selected = (!selection.trim().is_empty()).then_some(selection);
            s.context = context;
            s.ticket = if s.selected.is_none() && s.config.automatic_insertion {
                s.insertion.as_ref().and_then(Integration::prepare)
            } else {
                None
            };
        }
        if !(self.on_notes() && self.ui.window.is_active()) {
            self.ui.stack.set_visible_child_name("home");
        }
        self.clear_page();
        self.ui.page.write("", true);
        self.ui.cancel.set_visible(true);
        self.ui.keys.press(true);
        self.ui.carriage.set(Mood::Listening);
        self.status("Listening…");
        self.bar(Command::Listening { hands_free: false });
        self.banner("Wtype · Listening", "Speak now.", true);
    }

    fn stop_recording(&self) {
        let stopped = Instant::now();
        let in_app = self.ui.window.is_active();
        let mut s = self.state.borrow_mut();
        let Some(generation) = s.lifecycle.stop() else {
            return;
        };
        let (Some(recorder), config) = (s.recorder.take(), s.config.clone()) else {
            return;
        };
        s.in_flight = true;
        s.tap = None;
        let cancelled = Arc::new(AtomicBool::new(false));
        s.cancelled = Some(cancelled.clone());
        let session = s.live.take();
        let engine = s.engine.as_ref().map(|(_, e)| e.clone());
        let selected = s.selected.take();
        let context = std::mem::take(&mut s.context);
        let ticket = s.ticket.take();
        let replacing = std::mem::take(&mut s.replacing);
        let send = if in_app || config.delivery == "copy" {
            None
        } else {
            s.typer.as_ref().and_then(Typer::sender)
        };
        drop(s);

        self.ui.carriage.button.set_sensitive(false);
        self.ui.carriage.set(Mood::Thinking);
        self.ui.keys.press(false);
        self.status("Finishing the line…");
        self.bar(Command::Thinking);
        self.banner("Wtype · Transcribing", "Processing your recording…", false);

        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let check = || {
                    if cancelled.load(Ordering::Acquire) {
                        Err(Error::Cancelled)
                    } else {
                        Ok(())
                    }
                };
                let audio = recorder.stop()?;
                let speaking_seconds = live::decode_wav(&audio)
                    .map(|(samples, rate)| samples.len() as f64 / f64::from(rate))?;
                check()?;
                let processing = || {
                    let _ = tx.send(Message::Processing(generation));
                };
                let outcome = match engine {
                    Some(engine) => {
                        let rewrite = config.ai_polish || selected.is_some();
                        let cleanup = if rewrite {
                            let mut model = config.clone();
                            let local = is_loopback(&model.cleanup_url);
                            if local {
                                // A laptop can take a while to load and answer.
                                model.timeout_seconds = model.timeout_seconds.max(180);
                            }
                            let key = match security::load(&model.cleanup_url) {
                                Err(_) if local => String::new(),
                                key => key?,
                            };
                            Some(HttpProvider::new(model, String::new(), key)?)
                        } else {
                            None
                        };
                        let mut run = config.clone();
                        if !rewrite {
                            run.exact_wording = true;
                            run.output_language.clear();
                        }
                        let provider = live::LocalProvider::new(engine, session, cleanup);
                        pipeline::run_cancellable(
                            &provider,
                            &run,
                            audio,
                            selected.as_deref(),
                            &context,
                            processing,
                            &cancelled,
                        )?
                    }
                    None => {
                        let a = security::load(&config.transcription_url)?;
                        check()?;
                        let b = if config.exact_wording
                            && config.output_language.is_empty()
                            && selected.is_none()
                        {
                            String::new()
                        } else {
                            security::load(&config.cleanup_url)?
                        };
                        let provider = HttpProvider::new(config.clone(), a, b)?;
                        pipeline::run_cancellable(
                            &provider,
                            &config,
                            audio,
                            selected.as_deref(),
                            &context,
                            processing,
                            &cancelled,
                        )?
                    }
                };
                check()?;
                let mut outcome = outcome;
                let mut press_enter = false;
                if outcome.warning.is_none() && selected.is_none() {
                    let polished = polish::polish(
                        &outcome.text,
                        &polish::Options {
                            remove_fillers: config.remove_fillers,
                            spoken_commands: config.spoken_commands,
                            style: config.style,
                            dictionary: &config.vocabulary,
                            snippets: &config.snippets,
                        },
                    );
                    outcome.text = polished.text;
                    press_enter = polished.press_enter;
                }
                let delivered = deliver(
                    &outcome,
                    press_enter,
                    // A requested replacement goes straight back; other
                    // voice edits are reviewed first.
                    selected.is_some() && !replacing,
                    replacing,
                    in_app,
                    &config,
                    send,
                    ticket,
                    &cancelled,
                );
                Ok(Box::new(Finished {
                    edited: replacing,
                    outcome,
                    delivered,
                    wait: stopped.elapsed(),
                    speaking_seconds,
                }))
            })();
            let _ = tx.send(Message::Done(generation, result));
        });
    }

    /// Stop everything in progress without producing text.
    fn cancel(&self, message: &str) {
        let waiting;
        {
            let mut s = self.state.borrow_mut();
            if s.lifecycle.phase == Phase::Idle && !s.in_flight {
                return;
            }
            // Long enough to matter: keep it for a moment in case Esc was a slip.
            let worth_keeping = s.engine.is_some()
                && s.capture_ready
                && s.started.elapsed() >= Duration::from_millis(1500);
            let recording = s.recorder.take();
            s.cancelled_audio = recording
                .filter(|_| worth_keeping)
                .and_then(|r| r.stop().ok())
                .map(|audio| (Instant::now(), audio));
            s.live = None;
            s.tap = None;
            s.ticket = None;
            if let Some(cancelled) = &s.cancelled {
                cancelled.store(true, Ordering::Release);
            }
            s.lifecycle.cancel();
            s.shortcuts.reset();
            s.selected = None;
            s.context.clear();
            waiting = s.in_flight;
        }
        self.ui.carriage.button.set_sensitive(!waiting);
        self.ui.carriage.set(Mood::Idle);
        self.idle_controls();
        self.clear_page();
        self.app.withdraw_notification("dictation");
        self.bar(Command::Hide);
        let can_undo = self.state.borrow().cancelled_audio.is_some();
        self.ui.undo.set_visible(can_undo);
        self.status(if can_undo {
            "Cancelled. Undo within a minute if that was a mistake."
        } else if waiting {
            "Cancelled. Waiting for outstanding work; anything already typed cannot be recalled."
        } else {
            message
        });
    }

    fn tick(&self) {
        let (level, silent, became_ready, fault, full, nearly_full, left_running, countdown) = {
            let mut s = self.state.borrow_mut();
            if s.lifecycle.phase != Phase::Recording {
                return;
            }
            let level = s.tap.as_ref().and_then(|t| t()).map(|t| t.level());
            let mut became_ready = false;
            if !s.capture_ready && s.recorder.as_ref().is_some_and(Capture::ready) {
                s.capture_ready = true;
                s.started = Instant::now();
                s.watchdog = Watchdog::default();
                became_ready = true;
            }
            let elapsed = s.started.elapsed();
            let frames = s.recorder.as_ref().map(Capture::frames).unwrap_or(0);
            let fault = s.recorder.as_ref().is_some_and(Capture::failed)
                || (s.recorder.is_some() && s.watchdog.stalled(elapsed, frames));
            let limit = if s.engine.is_some() {
                LOCAL_SECONDS
            } else {
                CLOUD_SECONDS
            };
            let full = s.recorder.as_ref().is_some_and(Capture::full)
                || elapsed >= Duration::from_secs(limit);
            let silent = level
                .filter(|_| s.capture_ready)
                .and_then(|level| s.hearing.update(elapsed, level));
            let held = s.shortcuts.holding();
            let left_running = level
                .filter(|_| s.capture_ready)
                .and_then(|level| s.quiet.update(elapsed, level, held));
            // `Some` only when the number shown has to change.
            let shown = s.quiet.countdown(elapsed).filter(|_| s.capture_ready);
            let countdown = (shown != s.countdown).then_some(shown);
            s.countdown = shown;
            let nearly_full = !s.warned_full && elapsed + LAST_MINUTE >= Duration::from_secs(limit);
            s.warned_full |= nearly_full;
            (
                level,
                silent,
                became_ready,
                fault,
                full,
                nearly_full,
                left_running,
                countdown,
            )
        };
        if nearly_full {
            self.status("One minute left. Finish this thought, then carry on in a new one.");
            self.bar(Command::Notice {
                text: "One minute left".into(),
            });
        }
        if let Some(level) = level {
            self.ui.carriage.level(level);
            self.bar(Command::Level { value: level });
        }
        if let Some(silent) = silent {
            let (status, notice) = if silent {
                (
                    "I can't hear anything. Check the microphone isn't muted, or pick another in Settings.",
                    "I can't hear you. Is the microphone muted?",
                )
            } else {
                ("Listening. Speak normally.", "")
            };
            self.status(status);
            self.bar(Command::Notice {
                text: notice.into(),
            });
        }
        if let Some(countdown) = countdown {
            self.bar(Command::Countdown {
                seconds: countdown.unwrap_or(0),
            });
            match countdown {
                Some(seconds) => self.status(&format!(
                    "Quiet. Finishing in {seconds} s; speak to carry on."
                )),
                None => self.status("Listening. Speak normally."),
            }
        }
        if became_ready && self.ui.page.text().is_empty() {
            self.status("Listening. Speak normally.");
        }
        if fault {
            self.cancel("Microphone disconnected or capture failed. Reconnect and retry.");
            self.bar(Command::Error {
                message: "Microphone unavailable".into(),
            });
            self.banner(
                "Wtype · Microphone unavailable",
                "Recording stopped.",
                false,
            );
        } else if full || left_running == Some(true) {
            self.stop_recording();
        } else if left_running == Some(false) {
            // Nothing to type, and a model may invent words for silence.
            self.cancel("Stopped: nothing was heard.");
            // Cancelling offers an undo; say why it happened as well.
            self.status("Stopped after 30 seconds: nothing was heard.");
            self.bar(Command::Error {
                message: "Stopped: nothing was heard".into(),
            });
        }
    }

    fn receive(self: &Rc<Self>, message: Message) {
        match message {
            Message::Tray(action) => self.app.activate_action(
                match action {
                    tray::Action::Open => "show-result",
                    tray::Action::Toggle => "toggle-recording",
                    tray::Action::Cancel => "cancel-recording",
                    tray::Action::Quit => "quit",
                    tray::Action::PasteLast => "paste-last",
                },
                None,
            ),
            Message::TrayAvailable(available) => self.ui.tray_status.set_text(if available {
                "Top-bar indicator connected."
            } else {
                "No top-bar indicator on this desktop. Reopen Wtype from the app launcher."
            }),
            Message::ModelFolder(path) => self.ui.model_dir.set_text(&path),
            Message::Ollama(found) => self.use_model(found),
            Message::OpenFile(path) => self.transcribe(Source::File(path)),
            Message::Reading(id, text, done) => {
                if self.state.borrow().lifecycle.accepts(id) {
                    self.ui.page.write(&text, true);
                    self.status(&format!("Transcribing… {:.0}%", done * 100.0));
                }
            }
            Message::Read(id, result, recovered) => self.finish_file(id, result, recovered),
            Message::Devices(result) => match result {
                Ok(names) => {
                    let current = self.state.borrow().config.microphone.clone();
                    let list = &self.ui.mic_names;
                    let mut entries: Vec<&str> = vec!["System default"];
                    entries.extend(names.iter().map(String::as_str));
                    if !current.is_empty() && !names.contains(&current) {
                        entries.push(&current);
                    }
                    let selected = entries.iter().position(|n| *n == current).unwrap_or(0);
                    list.splice(0, list.n_items(), &entries);
                    self.ui.mic.set_selected(selected as u32);
                }
                Err(e) => self.status(&e.to_string()),
            },
            Message::Partial(id, text) => {
                let current = {
                    let s = self.state.borrow();
                    s.lifecycle.accepts(id)
                };
                if current {
                    self.ui.page.write(&text, true);
                    self.ui.notes_live.set_text(&text);
                    self.bar(Command::Partial { text });
                }
            }
            Message::Processing(id) => {
                let current = {
                    let mut s = self.state.borrow_mut();
                    let current =
                        s.lifecycle.accepts(id) && s.lifecycle.phase == Phase::Transcribing;
                    if current {
                        s.lifecycle.phase = Phase::Processing;
                    }
                    current
                };
                if current {
                    self.status("Polishing…");
                    self.banner("Wtype · Polishing", "Applying your preferences…", false);
                }
            }
            Message::Done(id, result) => self.finish(id, result),
            Message::Saved(result) => {
                self.ui.save.set_sensitive(true);
                self.state.borrow_mut().saving = false;
                match result {
                    Ok(config) => {
                        self.apply(*config);
                        self.status("Settings saved.");
                    }
                    Err(e) => self.status(&format!(
                        "{e} Settings were not applied; a key may already have been stored."
                    )),
                }
            }
            Message::KeysDeleted(result) => {
                self.state.borrow_mut().saving = false;
                self.status(
                    &result
                        .map(|_| "Provider keys deleted.".to_owned())
                        .unwrap_or_else(|e| {
                            format!("{e} Some keys may already have been deleted.")
                        }),
                );
            }
            Message::Shortcut(generation, _)
                if generation != self.state.borrow().portal_generation => {}
            Message::Shortcut(_, notice) => self.shortcut(notice),
        }
    }

    fn save_notes(&self) {
        self.pending_notes.set(None);
        let Some(path) = &self.notes_path else {
            return;
        };
        let text = views::contents(&self.ui.notes);
        if text.len() > NOTES_LIMIT {
            self.ui
                .notes_live
                .set_text("This note is too long to save. Move some of it elsewhere.");
        } else if let Err(e) = atomic_save(path, text.as_bytes()) {
            self.ui.notes_live.set_text(&e.to_string());
        }
    }

    /// Put dictated words at the cursor, spaced from what is already there.
    fn insert_note(&self, text: &str) {
        let buffer = self.ui.notes.buffer();
        buffer.delete_selection(true, true);
        let mut before = buffer.iter_at_mark(&buffer.get_insert());
        let space = before.backward_char()
            && !before.char().is_whitespace()
            && !text.starts_with(char::is_whitespace);
        if space {
            buffer.insert_at_cursor(" ");
        }
        buffer.insert_at_cursor(text);
        self.ui.notes.scroll_mark_onscreen(&buffer.get_insert());
    }

    fn on_notes(&self) -> bool {
        self.ui.stack.visible_child_name().as_deref() == Some("notes")
    }

    fn forget_cancelled(&self) {
        let expired = {
            let mut s = self.state.borrow_mut();
            let expired = s
                .cancelled_audio
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= UNDO);
            if expired {
                s.cancelled_audio = None;
            }
            expired
        };
        if expired {
            self.ui.undo.set_visible(false);
        }
    }

    fn undo_cancel(&self) {
        let audio = self.state.borrow_mut().cancelled_audio.take();
        if let Some((_, audio)) = audio {
            self.transcribe(Source::Cancelled(audio));
        }
    }

    /// Start or finish a spoken change to the text highlighted elsewhere.
    fn edit_selection(&self) {
        match self.phase() {
            Phase::Recording => return self.stop_recording(),
            Phase::Idle => {}
            _ => return,
        }
        if !typer::CAN_EDIT_SELECTION {
            return self.status("Editing by voice is only available on Linux for now.");
        }
        if !typer::installed("xclip") {
            self.status("Install xclip to edit highlighted text.");
            return self.bar(Command::Error {
                message: "Install xclip first".into(),
            });
        }
        let Some(text) = typer::highlighted_text() else {
            self.status("Highlight some text first, then press your edit key.");
            return self.bar(Command::Error {
                message: "Highlight some text first".into(),
            });
        };
        let start: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview: String = start.chars().take(60).collect();
        let more = if preview.len() < start.len() {
            "…"
        } else {
            ""
        };
        self.state.borrow_mut().command = Some(text);
        self.start_recording();
        self.state.borrow_mut().command = None;
        if self.phase() == Phase::Recording {
            self.state.borrow_mut().shortcuts.begin_manual();
            // Say what will change: the highlight may not be what was meant.
            self.bar(Command::Partial {
                text: format!("Editing “{preview}{more}”. Say the change."),
            });
            self.status("Say how the highlighted text should change.");
        }
    }

    /// Point voice editing at a model served by Ollama on this computer.
    fn find_ollama(&self) {
        self.status("Looking for Ollama…");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let answer = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(5))
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
                .and_then(|client| client.get("http://127.0.0.1:11434/api/tags").send().ok())
                .and_then(|response| response.json::<serde_json::Value>().ok());
            let found = match answer {
                None => Err("Ollama is not running. Start it, then try again."),
                Some(tags) => provider::local_model(&tags)
                    .ok_or("Ollama has no suitable model yet. Download one with “ollama pull”."),
            };
            let _ = tx.send(Message::Ollama(found));
        });
    }

    fn use_model(&self, found: std::result::Result<String, &'static str>) {
        let model = match found {
            Ok(model) => model,
            Err(problem) => return self.status(problem),
        };
        self.ui.cleanup_url.set_text("http://127.0.0.1:11434/v1");
        self.ui.cleanup_model.set_text(&model);
        let mut config = self.collect();
        config.cleanup_url = "http://127.0.0.1:11434/v1".into();
        config.cleanup_model = model.clone();
        let saved = config.save(&self.state.borrow().config_path);
        match saved {
            Ok(()) => {
                self.apply(config);
                self.status(&format!("Voice editing now uses {model} on this computer."));
            }
            Err(e) => self.status(&e.to_string()),
        }
    }

    /// Copy the command a desktop shortcut should run.
    fn copy_command(&self, button: &gtk::Button, flag: &str) {
        let program = std::env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
            .unwrap_or_else(|| "wtype-voice".into());
        button.clipboard().set_text(&format!("{program} {flag}"));
        button.set_label("Copied ✓");
    }

    /// Put the last dictation into the focused window again.
    fn paste_last(&self) {
        let (text, send, method) = {
            let s = self.state.borrow();
            if s.lifecycle.phase != Phase::Idle || s.in_flight {
                return;
            }
            let method = if s.config.delivery == "type" {
                Method::Type
            } else {
                Method::Paste
            };
            let send = (s.config.delivery != "copy")
                .then(|| s.typer.as_ref().and_then(Typer::sender))
                .flatten();
            (s.last.clone(), send, method)
        };
        let Some(text) = text else {
            return self.bar(Command::Error {
                message: "Nothing dictated yet".into(),
            });
        };
        match send.filter(|_| !self.ui.window.is_active()) {
            Some(send) => {
                std::thread::spawn(move || {
                    // Let the keys that asked for this be released first.
                    std::thread::sleep(Duration::from_millis(400));
                    send(format!("{text} "), false, method);
                });
                self.bar(Command::Done {
                    message: "Pasted again".into(),
                });
            }
            None => {
                let copied = typer::set_clipboard(&text);
                self.status(if copied {
                    "Last dictation copied. Press Ctrl+V to paste."
                } else {
                    "Could not copy. Open the Archive or dictate again."
                });
                self.bar(Command::Done {
                    message: "Copied · Ctrl+V".into(),
                });
            }
        }
    }

    /// Type out an audio or video file, or a recording that was cancelled.
    /// Nothing is sent to another window.
    fn transcribe(&self, source: Source) {
        let busy = {
            let s = self.state.borrow();
            s.in_flight || s.saving || s.lifecycle.phase != Phase::Idle
        };
        if busy {
            return self.status("Finish what is in progress first.");
        }
        if self.state.borrow().config.engine != "local" {
            return self.status(
                "Files are transcribed on this computer. Choose that under Settings, Advanced.",
            );
        }
        self.load_engine();
        let engine = self.state.borrow().engine.as_ref().map(|(_, e)| e.clone());
        let Some(engine) = engine else {
            return self.status("Speech model not found. Choose its folder on the home page.");
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let (generation, config) = {
            let mut s = self.state.borrow_mut();
            let Some(id) = s.lifecycle.start() else {
                return;
            };
            s.lifecycle.stop();
            s.in_flight = true;
            s.cancelled = Some(cancelled.clone());
            (id, s.config.clone())
        };
        self.ui.stack.set_visible_child_name("home");
        self.clear_page();
        self.ui.page.write("", true);
        self.ui.cancel.set_visible(true);
        self.ui.carriage.button.set_sensitive(false);
        self.ui.carriage.set(Mood::Thinking);
        let recovering = matches!(source, Source::Cancelled(_));
        self.status(if recovering {
            "Bringing it back…"
        } else {
            "Reading the file…"
        });

        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let media = match source {
                    Source::File(path) => media::decode(&path)?,
                    Source::Cancelled(wav) => {
                        let (samples, rate) = live::decode_wav(&wav)?;
                        media::Media {
                            audio: audio_dsp::resample(&samples, rate),
                            truncated: false,
                        }
                    }
                };
                let text = live::transcribe_long(&engine, &media.audio, |text, done| {
                    let _ = tx.send(Message::Reading(generation, text.into(), done));
                    !cancelled.load(Ordering::Acquire)
                })?;
                // Words in a recording are not commands to Wtype.
                let polished = polish::polish(
                    &text,
                    &polish::Options {
                        remove_fillers: config.remove_fillers,
                        // Words in a file are not commands; a recovered
                        // dictation keeps them.
                        spoken_commands: recovering && config.spoken_commands,
                        style: polish::Style::Standard,
                        dictionary: &config.vocabulary,
                        snippets: &[],
                    },
                );
                Ok((polished.text, media.truncated))
            })();
            let _ = tx.send(Message::Read(generation, result, recovering));
        });
    }

    fn finish_file(&self, id: u64, result: Result<(String, bool)>, recovered: bool) {
        let current = {
            let mut s = self.state.borrow_mut();
            s.in_flight = false;
            s.cancelled = None;
            s.lifecycle.finish(id)
        };
        self.ui.carriage.button.set_sensitive(true);
        self.idle_controls();
        if !current {
            return self.status("Cancelled.");
        }
        match result {
            Ok((text, truncated)) if !text.is_empty() => {
                self.ui.carriage.set(Mood::Done);
                let copied = recovered && typer::set_clipboard(&text);
                self.state.borrow_mut().last = Some(text.clone());
                self.show_result(&Outcome {
                    raw: String::new(),
                    text,
                    warning: None,
                });
                self.ui.save_text.set_visible(!recovered);
                self.status(if copied {
                    "Recovered and copied. Press Ctrl+V to paste it."
                } else if recovered {
                    "Recovered."
                } else if truncated {
                    "Only the first hour was transcribed. Copy it or save it."
                } else {
                    "Done. Copy it or save it."
                });
            }
            other => {
                self.ui.carriage.set(Mood::Idle);
                self.ui.page.clear();
                match other {
                    Err(e) => self.status(&e.to_string()),
                    Ok(_) => self.status("No words were found in that file."),
                }
            }
        }
    }

    fn choose_file(&self) {
        let dialog = gtk::FileChooserNative::new(
            Some("Choose a recording"),
            Some(&self.ui.window),
            gtk::FileChooserAction::Open,
            Some("Transcribe"),
            Some("Cancel"),
        );
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Audio and video"));
        filter.add_mime_type("audio/*");
        filter.add_mime_type("video/*");
        dialog.add_filter(&filter);
        let tx = self.tx.clone();
        let keep = RefCell::new(Some(dialog.clone()));
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|f| f.path()) {
                    let _ = tx.send(Message::OpenFile(path));
                }
            }
            keep.borrow_mut().take();
        });
        dialog.show();
    }

    fn save_text(&self) {
        let dialog = gtk::FileChooserNative::new(
            Some("Save the text"),
            Some(&self.ui.window),
            gtk::FileChooserAction::Save,
            Some("Save"),
            Some("Cancel"),
        );
        dialog.set_current_name("transcript.txt");
        let text = self.ui.page.text();
        let status = self.ui.status.clone();
        let keep = RefCell::new(Some(dialog.clone()));
        dialog.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let Some(path) = dialog.file().and_then(|f| f.path()) {
                    status.set_text(match std::fs::write(path, format!("{text}\n")) {
                        Ok(()) => "Saved.",
                        Err(_) => "Could not save there. Choose another folder.",
                    });
                }
            }
            keep.borrow_mut().take();
        });
        dialog.show();
    }

    fn finish(self: &Rc<Self>, id: u64, result: Result<Box<Finished>>) {
        let current = {
            let mut s = self.state.borrow_mut();
            s.in_flight = false;
            s.cancelled = None;
            let current = s.lifecycle.finish(id);
            if current {
                s.shortcuts.reset();
            }
            current
        };
        self.ui.carriage.button.set_sensitive(true);
        self.idle_controls();
        if !current {
            // Cancelled, but keys may already have reached the other window.
            if let Ok(f) = &result {
                if matches!(
                    f.delivered,
                    Delivered::Typed | Delivered::Inserted | Delivered::Unconfirmed
                ) {
                    self.show_result(&f.outcome);
                    return self.status(
                        "It was already typed before you cancelled. Check before repeating.",
                    );
                }
            }
            return self.status("Cancelled.");
        }
        let finished = match result {
            Ok(f) => *f,
            Err(e) => {
                let message = e.to_string();
                self.ui.carriage.set(Mood::Idle);
                self.ui.page.clear();
                self.status(&message);
                self.bar(Command::Error { message });
                return self.banner("Wtype · Dictation failed", "Open Wtype for details.", false);
            }
        };
        let Finished {
            edited,
            outcome,
            delivered,
            wait,
            speaking_seconds,
        } = finished;
        if outcome.text.is_empty() && matches!(delivered, Delivered::Nothing) {
            self.ui.carriage.set(Mood::Idle);
            self.ui.page.clear();
            self.status("I didn't catch any words. Try again, a little closer to the mic.");
            return self.bar(Command::Error {
                message: "No speech heard".into(),
            });
        }
        self.show_result(&outcome);
        if outcome.warning.is_none() && !outcome.text.is_empty() {
            self.state.borrow_mut().last = Some(outcome.text.clone());
        }
        if matches!(delivered, Delivered::Kept) && outcome.warning.is_none() {
            // Dictating into one of Wtype's own boxes.
            if self.on_notes() && self.notes_path.is_some() {
                self.insert_note(&outcome.text);
            } else if let Some(view) = gtk::prelude::GtkWindowExt::focus(&self.ui.window)
                .and_downcast::<gtk::TextView>()
                .filter(|v| v.is_editable() && *v != self.ui.selected)
            {
                view.buffer().insert_at_cursor(&outcome.text);
            }
        }
        let seconds = wait.as_secs_f64();
        let (short, long) = match delivered {
            Delivered::Typed if edited => ("Replaced", "Replaced your highlighted text"),
            Delivered::Typed => ("Typed", "Typed into your app"),
            Delivered::Inserted => ("Inserted", "Inserted into your app"),
            Delivered::Copied => ("Copied · Ctrl+V", "Copied. Press Ctrl+V to paste"),
            Delivered::NoClipboard => (
                "Open Wtype",
                "Could not copy. Install xclip; the text is on the page",
            ),
            Delivered::Unconfirmed => (
                "Check the app",
                "Not sure it arrived. Check the app before pasting again",
            ),
            _ => ("Ready", "Done"),
        };
        match &outcome.warning {
            Some(warning) => {
                self.ui.carriage.set(Mood::Idle);
                self.status(warning);
                self.bar(Command::Error {
                    message: if edited {
                        "Edit failed. Open Wtype"
                    } else {
                        "Polish failed. Open Wtype"
                    }
                    .into(),
                });
            }
            None => {
                self.ui.carriage.set(Mood::Done);
                self.status(&format!("{long} · {seconds:.2} s"));
                self.bar(Command::Done {
                    message: format!("{short} · {seconds:.2} s"),
                });
                self.banner("Wtype", long, false);
                if !edited {
                    self.record(&outcome.text, speaking_seconds, wait);
                }
            }
        }
    }

    /// Put the finished words on the page.
    fn show_result(&self, outcome: &Outcome) {
        let ui = &self.ui;
        ui.page.write(&outcome.text, false);
        ui.heard_text.set_text(&outcome.raw);
        ui.heard
            .set_visible(!outcome.raw.is_empty() && outcome.raw != outcome.text);
        ui.copy.set_label("Copy");
        ui.copy.set_visible(!outcome.text.is_empty());
        ui.fresh.set_visible(!outcome.text.is_empty());
        ui.fix.set_visible(!outcome.text.is_empty());
        ui.fix_panel.set_reveal_child(false);
        ui.save_text.set_visible(false);
    }

    /// Open the correction line, filled with whatever is highlighted.
    fn offer_correction(&self) {
        let ui = &self.ui;
        let open = !ui.fix_panel.reveals_child();
        let selected = ui.page.selection();
        ui.fix_panel.set_reveal_child(open || selected.is_some());
        let heard = selected.unwrap_or_default();
        ui.fix_heard.set_text(heard.trim());
        ui.fix_written.set_text("");
        if heard.is_empty() {
            ui.fix_heard.grab_focus();
        } else {
            ui.fix_written.grab_focus();
        }
    }

    /// Put a correction in the dictionary and on the page.
    fn learn_correction(self: &Rc<Self>) {
        let ui = &self.ui;
        let Some(line) = polish::correction(&ui.fix_heard.text(), &ui.fix_written.text()) else {
            return self.status("Give the wrong word, then how it should be written.");
        };
        let mut words = vocabulary(&views::contents(&ui.words));
        polish::learn(&mut words, line.clone());
        ui.words.buffer().set_text(&words.join("\n"));
        self.autosave();
        if !self.state.borrow().config.vocabulary.contains(&line) {
            return; // The status line says why it could not be saved.
        }
        let before = ui.page.text();
        let after = polish::replace_phrase(&before, &line);
        ui.page.write(&after, false);
        ui.fix_panel.set_reveal_child(false);
        ui.copy.set_label("Copy");
        // Keep the archived copy of this dictation in step with the page.
        let archived = {
            let mut s = self.state.borrow_mut();
            let path = s.history_path.clone();
            match s.history.entries.first_mut() {
                Some(entry) if entry.text == before && before != after => {
                    entry.text = after;
                    Some(s.history.save(&path))
                }
                _ => None,
            }
        };
        match &archived {
            Some(Err(e)) => self.status(&e.to_string()),
            _ => self.status("Remembered. Wtype will write it that way from now on."),
        }
        if archived.is_some() {
            self.refresh_history();
        }
    }

    /// Controls as they are while nothing is being recorded.
    fn idle_controls(&self) {
        if self.notes_path.is_some() {
            self.ui.notes_live.set_text("");
        }
        self.ui.cancel.set_visible(false);
        self.ui.keys.press(false);
    }

    fn clear_page(&self) {
        self.ui.page.clear();
        self.ui.heard.set_visible(false);
        self.ui.heard.set_expanded(false);
        self.ui.copy.set_visible(false);
        self.ui.fresh.set_visible(false);
        self.ui.fix.set_visible(false);
        self.ui.fix_panel.set_reveal_child(false);
        self.ui.save_text.set_visible(false);
        self.ui.undo.set_visible(false);
    }

    /// Update totals and, if enabled, history.
    fn record(self: &Rc<Self>, text: &str, speaking_seconds: f64, wait: Duration) {
        if text.is_empty() {
            return;
        }
        let mut failed = false;
        {
            let mut s = self.state.borrow_mut();
            s.stats.record(
                text.split_whitespace().count() as u64,
                speaking_seconds,
                wait.as_millis() as u64,
                today(),
            );
            let _ = s.stats.save(&s.stats_path);
            if s.config.save_history {
                let path = s.history_path.clone();
                failed = s
                    .history
                    .append(text)
                    .and_then(|_| s.history.save(&path))
                    .is_err();
            }
        }
        if failed {
            self.status("Result retained, but history could not be saved.");
        }
        self.refresh_stats();
        self.refresh_history();
    }

    fn refresh_stats(&self) {
        let s = self.state.borrow();
        let stats = &s.stats;
        let minutes = stats.minutes_saved();
        let saved = if minutes >= 90.0 {
            format!("{:.1} hours", minutes / 60.0)
        } else {
            format!("{minutes:.0} min")
        };
        let streak = stats.streak(today());
        let mut line = String::new();
        if stats.words > 0 {
            line = format!("{} words spoken", stats.words);
            if minutes >= 1.0 {
                line.push_str(&format!(" · {saved} saved over typing"));
            }
            if streak > 1 {
                line.push_str(&format!(" · {streak} days running"));
            }
        }
        self.ui.ledger.set_text(&line);
        if let Ok(date) = glib::DateTime::now_local().and_then(|d| d.format("%e %B %Y")) {
            self.ui.dateline.set_text(date.trim());
        }
    }

    fn refresh_history(self: &Rc<Self>) {
        let list = &self.ui.history_list;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let needle = self.ui.history_search.text().to_lowercase();
        let s = self.state.borrow();
        let mut shown = 0;
        for (index, entry) in s.history.entries.iter().enumerate() {
            if !needle.is_empty() && !entry.text.to_lowercase().contains(&needle) {
                continue;
            }
            shown += 1;
            let line = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let when = views::styled(&clock(entry.timestamp).to_uppercase(), &["postmark"]);
            when.set_hexpand(true);
            head.append(&when);
            let copy = views::stamp("Copy");
            let value = entry.text.clone();
            copy.connect_clicked(move |button| {
                button.clipboard().set_text(&value);
                button.set_label("Copied ✓");
            });
            head.append(&copy);
            let remove = views::stamp("Delete");
            let weak = Rc::downgrade(self);
            remove.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade() {
                    this.delete_entry(index);
                }
            });
            head.append(&remove);
            line.append(&head);
            let text = views::styled(&entry.text, &["quote"]);
            text.set_selectable(true);
            line.append(&text);
            list.append(&line);
        }
        list.set_visible(shown > 0);
        self.ui
            .clear_history
            .set_visible(!s.history.entries.is_empty());
        self.ui
            .history_search
            .set_visible(!s.history.entries.is_empty());
        self.ui.history_empty.set_visible(shown == 0);
        self.ui.history_empty.set_text(if !needle.is_empty() {
            "Nothing matches that."
        } else if s.config.save_history {
            "Nothing here yet. Your next dictation will be filed."
        } else {
            "The archive is off, so nothing is kept. Tick the box above to start one."
        });
    }

    fn delete_entry(self: &Rc<Self>, index: usize) {
        let saved = {
            let mut s = self.state.borrow_mut();
            if index >= s.history.entries.len() {
                return;
            }
            s.history.entries.remove(index);
            s.history.save(&s.history_path)
        };
        if let Err(e) = saved {
            self.status(&e.to_string());
        }
        // Rebuild after the button's handler has returned.
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh_history();
            }
        });
    }

    fn refresh_snippets(self: &Rc<Self>) {
        let list = &self.ui.snippet_list;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        let snippets = self.state.borrow().config.snippets.clone();
        list.set_visible(!snippets.is_empty());
        for (index, snippet) in snippets.iter().enumerate() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let text = gtk::Label::new(Some(&format!(
                "“{}”  →  {}",
                snippet.trigger,
                snippet.text.replace('\n', " ⏎ ")
            )));
            text.set_wrap(true);
            text.set_max_width_chars(60);
            text.set_xalign(0.0);
            text.set_hexpand(true);
            let remove = views::stamp("Remove");
            let this = Rc::downgrade(self);
            remove.connect_clicked(move |_| {
                if let Some(this) = this.upgrade() {
                    {
                        let mut s = this.state.borrow_mut();
                        if index < s.config.snippets.len() {
                            s.config.snippets.remove(index);
                        }
                    }
                    this.autosave();
                    // Rebuild after this button's handler has returned.
                    let weak = Rc::downgrade(&this);
                    glib::idle_add_local_once(move || {
                        if let Some(this) = weak.upgrade() {
                            this.refresh_snippets();
                        }
                    });
                }
            });
            line.append(&text);
            line.append(&remove);
            list.append(&line);
        }
    }

    /// The getting-started note, the talk keys and the page's prompt.
    fn refresh_setup(&self) {
        let s = self.state.borrow();
        let ui = &self.ui;
        let model_ok = if s.config.engine != "local" {
            ui.model_step.set(true, "Using your cloud provider.", false);
            true
        } else {
            match &s.engine {
                None if s.resting => {
                    ui.model_step.set(
                        true,
                        "Resting to save memory. It wakes when you talk.",
                        false,
                    );
                    true
                }
                None => {
                    ui.model_step.set(
                        false,
                        "Choose the folder holding the Parakeet v3 int8 files.",
                        true,
                    );
                    false
                }
                Some((_, engine)) => match engine.status() {
                    None => {
                        ui.model_step.set(false, "Warming up…", false);
                        false
                    }
                    Some(Ok(())) => {
                        ui.model_step.set(true, "On this computer, ready.", false);
                        true
                    }
                    Some(Err(message)) => {
                        ui.model_step.set(false, message, true);
                        false
                    }
                },
            }
        };

        let typing = s.typer.as_ref().map(Typer::state);
        let typing_ok = s.config.delivery == "copy" || typing == Some(typer::State::Ready);
        match typing {
            _ if s.config.delivery == "copy" => {
                ui.typing_step
                    .set(true, "Set to copy only, in Settings.", false)
            }
            None => ui.typing_step.set(
                false,
                "Approve your desktop's question once. Keyboard only.",
                true,
            ),
            Some(typer::State::Connecting) => {
                ui.typing_step
                    .set(false, "Waiting for your answer in the dialog…", false)
            }
            Some(typer::State::Ready) => {
                ui.typing_step
                    .set(true, "Your words land where the cursor is.", false)
            }
            Some(typer::State::Unavailable) => ui.typing_step.set(
                false,
                "That was not allowed. Until it is, text is copied instead.",
                true,
            ),
        }

        let pending = s.bindings.is_none() && s.portal_stop.is_some();
        ui.shortcut_step.set(
            s.bindings.is_some(),
            match &s.bindings {
                Some(_) => "Set. Hold it anywhere and talk.",
                None if pending => "Waiting for your answer in the dialog…",
                None => "One key combination that works in every app.",
            },
            s.bindings.is_none() && !pending,
        );
        ui.shortcut_button.set_label(if s.portal_stop.is_some() {
            "Turn off"
        } else {
            "Set shortcut"
        });
        let tried = s.stats.dictations > 0;
        ui.try_step.set(
            tried,
            "Click into any text box, hold your key, say hello, let go.",
            false,
        );
        ui.note
            // Desktops without global shortcuts never finish step three.
            .set_visible(!(model_ok && typing_ok && tried));

        match &s.bindings {
            Some(b) => {
                let names = key_names(&b.hold);
                ui.keys
                    .show("Hold", &names, "and talk. Tap for hands-free.");
                ui.page.set_placeholder(&format!(
                    "Hold {} and talk.\nIt is typed here.",
                    names.join(" + ")
                ));
            }
            None => {
                ui.keys.show("Press Speak to try it right now.", &[], "");
                ui.page.set_placeholder(views::EMPTY_PAGE);
            }
        }
    }

    fn start_shortcuts(&self) {
        let mut s = self.state.borrow_mut();
        s.portal_generation += 1;
        let generation = s.portal_generation;
        let tx = self.tx.clone();
        s.portal_stop = Some(portal::start(
            s.config.hold_shortcut.clone(),
            s.config.toggle_shortcut.clone(),
            s.config.extra_shortcuts(),
            move |notice| {
                let _ = tx.send(Message::Shortcut(generation, notice));
            },
        ));
        drop(s);
        self.ui
            .shortcut_status
            .set_text("Requesting desktop shortcut permission…");
    }

    /// The shortcut session ended; a recording it controlled cannot be stopped by it.
    fn lost_shortcuts(&self, message: &str) {
        {
            let mut s = self.state.borrow_mut();
            s.shortcuts.disconnect();
            s.bindings = None;
        }
        if self.phase() == Phase::Recording {
            self.cancel(message);
        }
    }

    fn shortcut(&self, notice: portal::Notice) {
        match notice {
            portal::Notice::Progress(stage) => self.ui.shortcut_status.set_text(stage.message()),
            portal::Notice::Ready(bindings) => {
                let changed = self
                    .state
                    .borrow()
                    .bindings
                    .as_ref()
                    .is_some_and(|old| *old != bindings);
                if changed {
                    self.lost_shortcuts("Recording cancelled because shortcut bindings changed.");
                }
                self.ui.shortcut_status.set_text(&format!(
                    "Hold: {} · Toggle: {}",
                    bindings.hold, bindings.toggle
                ));
                let remember = {
                    let mut s = self.state.borrow_mut();
                    s.bindings = Some(bindings);
                    !std::mem::replace(&mut s.config.shortcuts_enabled, true)
                };
                if remember {
                    self.autosave();
                }
                self.refresh_setup();
            }
            portal::Notice::Unavailable(failure) => {
                self.ui.shortcut_status.set_text(failure.message());
                self.state.borrow_mut().portal_stop.take();
                self.lost_shortcuts("Recording cancelled because the shortcut session ended.");
                self.refresh_setup();
            }
            portal::Notice::Event(event) => self.shortcut_event(event),
        }
    }

    fn shortcut_event(&self, event: Event) {
        if let Event::Pressed(extra) = event {
            return match extra {
                Extra::PasteLast => self.paste_last(),
                Extra::Cancel => self.cancel("Recording cancelled."),
                Extra::EditSelection => self.edit_selection(),
            };
        }
        let (action, phase, latched) = {
            let mut s = self.state.borrow_mut();
            let phase = s.lifecycle.phase;
            let mut latched = false;
            if event == Event::HoldDown {
                s.pressed = Instant::now();
            } else if event == Event::HoldUp
                && phase == Phase::Recording
                && s.pressed.elapsed() < TAP
                && s.shortcuts.holding()
            {
                s.shortcuts.latch();
                latched = true;
            }
            let busy =
                matches!(phase, Phase::Transcribing | Phase::Processing) || s.in_flight || s.saving;
            (s.shortcuts.event(event, busy), phase, latched)
        };
        if latched {
            self.status("Hands-free. Tap the shortcut again to finish.");
            self.bar(Command::Listening { hands_free: true });
        }
        match (action, phase) {
            (Some(Action::Start), Phase::Idle) => {
                self.start_recording();
                if event == Event::ToggleDown && self.phase() == Phase::Recording {
                    self.bar(Command::Listening { hands_free: true });
                }
            }
            (Some(Action::Stop), Phase::Recording) => self.stop_recording(),
            _ => {}
        }
    }

    /// Settings controls, read without the provider fields, which need the Save button.
    fn collect(&self) -> Config {
        let ui = &self.ui;
        let mut config = self.state.borrow().config.clone();
        config.delivery = views::DELIVERIES
            [(ui.delivery.selected() as usize).min(views::DELIVERIES.len() - 1)]
        .into();
        config.style = views::STYLES[(ui.style.selected() as usize).min(views::STYLES.len() - 1)];
        config.engine =
            views::ENGINES[(ui.engine.selected() as usize).min(views::ENGINES.len() - 1)].into();
        config.model_dir = ui.model_dir.text().trim().into();
        config.microphone = match ui.mic.selected() {
            0 => String::new(),
            n => ui
                .mic_names
                .string(n)
                .map(|s| s.to_string())
                .unwrap_or_default(),
        };
        config.remove_fillers = ui.fillers.is_active();
        config.spoken_commands = ui.commands.is_active();
        config.floating_bar = ui.floating_bar.is_active();
        config.free_memory_when_idle = ui.free_memory.is_active();
        config.run_in_background = ui.background.is_active();
        config.recording_popup = ui.popup.is_active();
        config.automatic_insertion = ui.accessibility.is_active();
        config.ai_polish = ui.ai_polish.is_active();
        config.exact_wording = ui.exact.is_active();
        config.save_history = ui.history_opt.is_active();
        config.vocabulary = vocabulary(&views::contents(&ui.words));
        config.hold_shortcut = ui.hold.text().trim().into();
        config.toggle_shortcut = ui.toggle.text().trim().into();
        config.paste_shortcut = ui.paste_key.text().trim().into();
        config.cancel_shortcut = ui.cancel_key.text().trim().into();
        config.edit_shortcut = ui.edit_key.text().trim().into();
        config
    }

    fn autosave(&self) {
        self.pending_save.set(None);
        if self.state.borrow().saving {
            self.pending_save.set(Some(Instant::now()));
            return;
        }
        let mut config = self.collect();
        config.setup_complete |= config.engine == "local";
        let saved = {
            let s = self.state.borrow();
            config.save(&s.config_path)
        };
        match saved {
            Ok(()) => self.apply(config),
            Err(e) => self.status(&e.to_string()),
        }
    }

    /// Make a saved configuration take effect.
    fn apply(&self, config: Config) {
        let new_keys = {
            let s = self.state.borrow();
            s.portal_stop.is_some()
                && (config.hold_shortcut != s.config.hold_shortcut
                    || config.toggle_shortcut != s.config.toggle_shortcut
                    || config.extra_shortcuts() != s.config.extra_shortcuts())
        };
        {
            let mut s = self.state.borrow_mut();
            // Changing where or how speech is recognised wakes a resting model.
            if config.engine != s.config.engine
                || config.model_dir != s.config.model_dir
                || !config.free_memory_when_idle
            {
                s.resting = false;
            }
            if config.automatic_insertion && s.insertion.is_none() {
                s.insertion = Some(Integration::start());
            }
            if !config.automatic_insertion {
                if let Some(insertion) = s.insertion.take() {
                    insertion.stop();
                }
            }
            if !config.floating_bar {
                s.bar.send(&Command::Hide);
            } else {
                self.app.withdraw_notification("dictation");
            }
            s.config = config;
        }
        if new_keys {
            // Register again, so the new keys work at once.
            self.state.borrow_mut().portal_stop.take();
            self.lost_shortcuts("Recording cancelled because the shortcuts changed.");
            self.start_shortcuts();
        }
        let keep = self.state.borrow().config.run_in_background;
        let held = self.background.borrow().is_some();
        if keep && !held {
            *self.background.borrow_mut() = Some(self.app.hold());
        }
        if !keep {
            self.background.borrow_mut().take();
        }
        // A new model or engine loads in the background, ready for next time.
        if self.phase() == Phase::Idle && !self.state.borrow().resting {
            self.load_engine();
        }
        self.refresh_setup();
    }

    fn connect(self: &Rc<Self>) {
        let ui = &self.ui;
        macro_rules! on {
            ($widget:expr, $signal:ident, |$this:ident $(, $arg:tt)*| $body:expr) => {{
                let weak = Rc::downgrade(self);
                $widget.$signal(move |$($arg),*| {
                    if let Some($this) = weak.upgrade() {
                        $body;
                    }
                });
            }};
        }
        // The carriage starts a hands-free recording the toggle shortcut can stop.
        fn manual(this: &App) {
            let idle = this.phase() == Phase::Idle;
            this.toggle_recording();
            if idle && this.phase() == Phase::Recording {
                this.state.borrow_mut().shortcuts.begin_manual();
            }
        }
        on!(ui.carriage.button, connect_clicked, |this, _| manual(&this));
        on!(ui.cancel, connect_clicked, |this, _| this
            .cancel("Cancelled. Nothing was kept."));
        on!(ui.copy, connect_clicked, |this, button| {
            button.clipboard().set_text(&this.ui.page.text());
            button.set_label("Copied ✓");
        });
        on!(ui.fix, connect_clicked, |this, _| this.offer_correction());
        on!(ui.open_file, connect_clicked, |this, _| this.choose_file());
        on!(ui.save_text, connect_clicked, |this, _| this.save_text());
        let drop = gtk::DropTarget::new(gtk::gio::File::static_type(), gtk::gdk::DragAction::COPY);
        // Before any text box can take the file's name as typed text.
        drop.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        drop.connect_drop(move |_, value, _, _| {
            let path = value.get::<gtk::gio::File>().ok().and_then(|f| f.path());
            match (path, weak.upgrade()) {
                (Some(path), Some(this)) => {
                    this.transcribe(Source::File(path));
                    true
                }
                _ => false,
            }
        });
        ui.window.add_controller(drop);
        on!(ui.fix_save, connect_clicked, |this, _| this
            .learn_correction());
        on!(ui.fix_heard, connect_activate, |this, _| this
            .ui
            .fix_written
            .grab_focus());
        on!(ui.fix_written, connect_activate, |this, _| this
            .learn_correction());
        on!(ui.fresh, connect_clicked, |this, _| {
            this.clear_page();
            this.status("Ready.");
        });

        // Esc cancels; Ctrl+1 to Ctrl+4 turn to a tab.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(this) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if key == gtk::gdk::Key::Escape && this.ui.fix_panel.reveals_child() {
                this.ui.fix_panel.set_reveal_child(false);
                return glib::Propagation::Stop;
            }
            if key == gtk::gdk::Key::Escape && this.phase() != Phase::Idle {
                this.cancel("Cancelled. Nothing was kept.");
                return glib::Propagation::Stop;
            }
            if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                let page = match key {
                    gtk::gdk::Key::_1 => Some("home"),
                    gtk::gdk::Key::_2 => Some("notes"),
                    gtk::gdk::Key::_3 => Some("history"),
                    gtk::gdk::Key::_4 => Some("words"),
                    gtk::gdk::Key::_5 => Some("settings"),
                    _ => None,
                };
                if let Some(page) = page {
                    this.ui.stack.set_visible_child_name(page);
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        ui.window.add_controller(keys);

        for name in ["toggle-recording", "stop-recording", "cancel-recording"] {
            let action = gtk::gio::SimpleAction::new(name, None);
            on!(action, connect_activate, |this, _, _| match name {
                "cancel-recording" => this.cancel("Recording cancelled."),
                "stop-recording" if this.phase() != Phase::Recording => {}
                _ => manual(&this),
            });
            self.app.add_action(&action);
        }
        let paste = gtk::gio::SimpleAction::new("paste-last", None);
        on!(paste, connect_activate, |this, _, _| this.paste_last());
        self.app.add_action(&paste);
        on!(ui.undo, connect_clicked, |this, _| this.undo_cancel());
        let edit = gtk::gio::SimpleAction::new("edit-selection", None);
        on!(edit, connect_activate, |this, _, _| this.edit_selection());
        self.app.add_action(&edit);
        on!(ui.use_ollama, connect_clicked, |this, _| this.find_ollama());
        on!(ui.copy_edit_command, connect_clicked, |this, button| this
            .copy_command(button, "--edit-selection"));
        on!(ui.copy_paste_command, connect_clicked, |this, button| this
            .copy_command(button, "--paste-last"));
        on!(ui.notes_dictate, connect_clicked, |this, _| manual(&this));
        on!(ui.notes_copy, connect_clicked, |this, button| {
            button
                .clipboard()
                .set_text(&views::contents(&this.ui.notes));
        });
        let weak = Rc::downgrade(self);
        ui.notes.buffer().connect_changed(move |_| {
            if let Some(this) = weak.upgrade() {
                this.pending_notes.set(Some(Instant::now()));
            }
        });

        let show = gtk::gio::SimpleAction::new("show-result", None);
        on!(show, connect_activate, |this, _, _| {
            this.ui.stack.set_visible_child_name("home");
            this.ui.window.present();
        });
        self.app.add_action(&show);

        macro_rules! dirty {
            ($($widget:ident . $signal:ident),*) => {$(
                on!(ui.$widget, $signal, |this, _| this.pending_save.set(Some(Instant::now())));
            )*};
        }
        dirty!(
            delivery.connect_selected_notify,
            style.connect_selected_notify,
            engine.connect_selected_notify,
            mic.connect_selected_notify,
            model_dir.connect_changed,
            hold.connect_changed,
            toggle.connect_changed,
            paste_key.connect_changed,
            cancel_key.connect_changed,
            edit_key.connect_changed,
            fillers.connect_active_notify,
            commands.connect_active_notify,
            floating_bar.connect_active_notify,
            free_memory.connect_active_notify,
            background.connect_active_notify,
            popup.connect_active_notify,
            accessibility.connect_active_notify,
            ai_polish.connect_active_notify,
            exact.connect_active_notify,
            history_opt.connect_toggled
        );
        on!(ui.words.buffer(), connect_changed, |this, _| this
            .pending_save
            .set(Some(Instant::now())));
        on!(ui.autostart, connect_active_notify, |this, control| {
            if let Err(e) = set_autostart(control.is_active()) {
                this.status(&e.to_string());
            }
        });

        // Opening Settings lists the microphones that are plugged in now.
        on!(
            ui.stack,
            connect_visible_child_name_notify,
            |this, stack| {
                if stack.visible_child_name().as_deref() == Some("settings") {
                    let tx = this.tx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(Message::Devices(wtype_voice::audio::devices()));
                    });
                }
            }
        );

        on!(ui.snippet_add, connect_clicked, |this, _| {
            let trigger = this.ui.snippet_trigger.text().trim().to_owned();
            let text = this.ui.snippet_text.text().replace("\\n", "\n");
            if trigger.is_empty() || text.is_empty() {
                this.ui
                    .snippet_trigger
                    .set_placeholder_text(Some("needed: what you say"));
                this.ui
                    .snippet_text
                    .set_placeholder_text(Some("needed: what gets typed"));
            } else {
                let mut candidate = this.state.borrow().config.clone();
                candidate.snippets.push(Snippet { trigger, text });
                match candidate.validate() {
                    Ok(()) => {
                        this.state.borrow_mut().config.snippets = candidate.snippets;
                        this.autosave();
                        this.ui.snippet_trigger.set_text("");
                        this.ui.snippet_text.set_text("");
                        this.refresh_snippets();
                    }
                    Err(e) => this.status(&e.to_string()),
                }
            }
        });

        on!(ui.history_search, connect_search_changed, |this, _| this
            .refresh_history());
        // Clearing cannot be undone, so it takes a second click.
        on!(ui.clear_history, connect_clicked, |this, button| {
            if button.label().as_deref() != Some("Click again to erase everything") {
                button.set_label("Click again to erase everything");
                let button = button.clone();
                glib::timeout_add_local_once(Duration::from_secs(4), move || {
                    button.set_label("Clear the archive");
                });
                return;
            }
            button.set_label("Clear the archive");
            let empty = History::default();
            let result = empty.save(&this.state.borrow().history_path);
            match result {
                Ok(()) => {
                    {
                        let mut s = this.state.borrow_mut();
                        s.history = empty;
                        s.history_broken = false;
                    }
                    this.ui.history_opt.set_sensitive(true);
                    this.refresh_history();
                }
                Err(e) => this.status(&e.to_string()),
            }
        });
        on!(ui.history_opt, connect_toggled, |this, control| {
            this.state.borrow_mut().config.save_history = control.is_active();
            this.refresh_history();
        });

        on!(ui.model_step.button, connect_clicked, |this, _| {
            // FileChooserNative keeps the GTK 4.0 baseline; FileDialog needs 4.10.
            let dialog = gtk::FileChooserNative::new(
                Some("Choose the speech model folder"),
                Some(&this.ui.window),
                gtk::FileChooserAction::SelectFolder,
                Some("Choose"),
                Some("Cancel"),
            );
            let tx = this.tx.clone();
            let keep = RefCell::new(Some(dialog.clone()));
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    if let Some(path) = dialog.file().and_then(|f| f.path()) {
                        let _ = tx.send(Message::ModelFolder(path.to_string_lossy().into()));
                    }
                }
                keep.borrow_mut().take();
            });
            dialog.show();
        });
        on!(ui.typing_step.button, connect_clicked, |this, _| {
            {
                let mut s = this.state.borrow_mut();
                s.typer = Some(Typer::start(s.token_path.clone()));
            }
            this.refresh_setup();
        });
        on!(ui.shortcut_step.button, connect_clicked, |this, _| this
            .switch_shortcuts());
        on!(ui.shortcut_button, connect_clicked, |this, _| this
            .switch_shortcuts());

        on!(ui.save, connect_clicked, |this, _| this.save_providers());
        on!(ui.delete_keys, connect_clicked, |this, _| this
            .delete_keys());

        let quit = gtk::gio::SimpleAction::new("quit", None);
        on!(quit, connect_activate, |this, _, _| {
            this.shutdown();
            for window in this.app.windows() {
                window.destroy();
            }
            this.app.quit();
        });
        self.app.add_action(&quit);
        on!(self.app, connect_shutdown, |this, _| this.shutdown());

        let weak = Rc::downgrade(self);
        ui.window.connect_close_request(move |window| {
            let Some(this) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if this.pending_save.get().is_some() {
                this.autosave();
            }
            if this.pending_notes.get().is_some() {
                this.save_notes();
            }
            if this.state.borrow().config.run_in_background {
                window.set_visible(false);
                let n = gtk::gio::Notification::new("Wtype is still running");
                n.set_body(Some(
                    "Your talk key still works. Open Wtype from the launcher.",
                ));
                n.set_default_action("app.show-result");
                n.add_button("Quit Wtype", "app.quit");
                this.app.send_notification(Some("background"), &n);
            } else {
                this.app.activate_action("quit", None);
            }
            glib::Propagation::Stop
        });
    }

    /// Turn the global shortcuts on, or off if they are on.
    fn switch_shortcuts(&self) {
        let stop = self.state.borrow_mut().portal_stop.take();
        match stop {
            Some(stop) => {
                let _ = stop.send(());
                {
                    let mut s = self.state.borrow_mut();
                    s.portal_generation += 1;
                    s.config.shortcuts_enabled = false;
                }
                self.lost_shortcuts("Recording cancelled: the shortcut was turned off.");
                self.ui
                    .shortcut_status
                    .set_text("Global shortcuts are off.");
                self.autosave();
            }
            None => self.start_shortcuts(),
        }
        self.refresh_setup();
    }

    fn save_providers(&self) {
        let ui = &self.ui;
        {
            let s = self.state.borrow();
            if s.lifecycle.phase != Phase::Idle || s.in_flight || s.saving {
                drop(s);
                return self.status("Wait for dictation to finish before saving settings.");
            }
        }
        let mut config = self.collect();
        config.transcription_url = ui
            .transcription_url
            .text()
            .trim()
            .trim_end_matches('/')
            .into();
        config.cleanup_url = ui.cleanup_url.text().trim().trim_end_matches('/').into();
        config.transcription_model = ui.transcription_model.text().trim().into();
        config.cleanup_model = ui.cleanup_model.text().trim().into();
        config.language = ui.language.text().trim().into();
        config.output_language = ui.output_language.text().trim().into();
        config.timeout_seconds = ui.timeout.text().parse().unwrap_or(0);
        config.custom_prompt = views::contents(&ui.prompt);
        config.setup_complete = true;
        if let Err(e) = config.validate() {
            return self.status(&e.to_string());
        }
        let a = zeroize::Zeroizing::new(ui.transcription_key.text().to_string());
        let b = zeroize::Zeroizing::new(ui.cleanup_key.text().to_string());
        ui.transcription_key.set_text("");
        ui.cleanup_key.set_text("");
        self.pending_save.set(None);
        let path = {
            let mut s = self.state.borrow_mut();
            s.saving = true;
            s.config_path.clone()
        };
        ui.save.set_sensitive(false);
        self.status("Saving… Unlock your desktop keyring if prompted.");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                credentials::save(&security::DesktopStore, &config, &a, &b)?;
                config.save(&path)?;
                Ok(Box::new(config))
            })();
            let _ = tx.send(Message::Saved(result));
        });
    }

    fn delete_keys(&self) {
        let config = {
            let mut s = self.state.borrow_mut();
            if s.saving || s.in_flight || s.lifecycle.phase != Phase::Idle {
                drop(s);
                return self.status("Wait for dictation to finish before deleting keys.");
            }
            s.saving = true;
            s.config.clone()
        };
        self.status("Deleting provider keys… Unlock your desktop keyring if prompted.");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Message::KeysDeleted(credentials::delete(
                &security::DesktopStore,
                &config,
            )));
        });
    }

    fn shutdown(&self) {
        if self.pending_notes.get().is_some() {
            self.save_notes();
        }
        if self.pending_save.get().is_some() {
            self.autosave();
        }
        {
            let mut s = self.state.borrow_mut();
            s.recorder = None;
            s.live = None;
            s.ticket = None;
            s.typer = None;
            s.lifecycle.cancel();
            if let Some(cancelled) = &s.cancelled {
                cancelled.store(true, Ordering::Release);
            }
            if let Some(insertion) = s.insertion.take() {
                insertion.stop();
            }
            if let Some(stop) = s.portal_stop.take() {
                let _ = stop.send(());
            }
            s.bar.send(&Command::Hide);
        }
        if let Some(stop) = self.tray_stop.borrow_mut().take() {
            let _ = stop.send(());
        }
        self.background.borrow_mut().take();
        self.app.withdraw_notification("dictation");
        self.app.withdraw_notification("background");
    }
}

/// Hand the finished text to its destination. Runs on the worker thread.
#[allow(clippy::too_many_arguments)]
fn deliver(
    outcome: &Outcome,
    press_enter: bool,
    editing: bool,
    replacing: bool,
    in_app: bool,
    config: &Config,
    send: Option<impl FnOnce(String, bool, Method) -> bool>,
    ticket: Option<Ticket>,
    cancelled: &Arc<AtomicBool>,
) -> Delivered {
    if outcome.text.is_empty() && !press_enter {
        return Delivered::Nothing;
    }
    // Failed cleanup and voice edits are reviewed before they go anywhere.
    if in_app || editing || outcome.warning.is_some() {
        return Delivered::Kept;
    }
    if let Some(send) = send {
        let mut text = outcome.text.clone();
        // The next dictation should not run into this one.
        if !press_enter && !replacing && !text.ends_with(char::is_whitespace) {
            text.push(' ');
        }
        let method = if config.delivery == "type" && !replacing {
            Method::Type
        } else {
            Method::Paste
        };
        return if send(text, press_enter, method) {
            Delivered::Typed
        } else {
            Delivered::Unconfirmed
        };
    }
    if config.delivery != "copy" {
        if let Some(ticket) = ticket {
            match ticket.deliver(outcome.text.clone(), cancelled.clone()) {
                Delivery::Inserted => return Delivered::Inserted,
                Delivery::Unconfirmed => return Delivered::Unconfirmed,
                _ => {}
            }
        }
    }
    if typer::set_clipboard(&outcome.text) {
        Delivered::Copied
    } else {
        Delivered::NoClipboard
    }
}
