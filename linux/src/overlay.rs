//! The floating dictation bar. It runs as a child process on XWayland, because
//! only an override-redirect X11 window can stay on top of other applications on
//! GNOME without ever taking keyboard focus. The parent sends one JSON command
//! per line; clicks come back as "stop" or "cancel".

use gtk::{cairo, gdk, glib, pango, prelude::*};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::VecDeque,
    f64::consts::{PI, TAU},
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Stdio},
    rc::Rc,
    sync::mpsc,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Command {
    Listening {
        hands_free: bool,
    },
    Level {
        value: f32,
    },
    Partial {
        text: String,
    },
    Thinking,
    /// A warning while listening; empty text takes it away.
    Notice {
        text: String,
    },
    /// Hands-free is about to finish for quiet; zero takes the countdown away.
    Countdown {
        seconds: u8,
    },
    Done {
        message: String,
    },
    Error {
        message: String,
    },
    Hide,
}

/// Parent-side handle. The child is started on first use and restarted if it dies.
pub struct Bar {
    child: Option<(Child, ChildStdin)>,
    clicks: mpsc::Sender<String>,
}
impl Bar {
    pub fn new(clicks: mpsc::Sender<String>) -> Self {
        Self {
            child: None,
            clicks,
        }
    }
    fn spawn(&mut self) -> Option<()> {
        // The slip needs an X display; Windows and macOS do not have it yet.
        if !cfg!(target_os = "linux") {
            return None;
        }
        std::env::var_os("DISPLAY")?;
        // /proc/self/exe stays valid even if the binary is rebuilt underneath us.
        let mut child = std::process::Command::new("/proc/self/exe")
            .arg("--overlay")
            .env("GDK_BACKEND", "x11")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let input = child.stdin.take()?;
        let output = child.stdout.take()?;
        let clicks = self.clicks.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if clicks.send(line).is_err() {
                    break;
                }
            }
        });
        self.child = Some((child, input));
        Some(())
    }
    pub fn send(&mut self, command: &Command) {
        if let Some((child, _)) = &mut self.child {
            if !matches!(child.try_wait(), Ok(None)) {
                self.child = None;
            }
        }
        if self.child.is_none() && (matches!(command, Command::Hide) || self.spawn().is_none()) {
            return;
        }
        if let (Some((_, input)), Ok(mut line)) = (&mut self.child, serde_json::to_string(command))
        {
            line.push('\n');
            if input.write_all(line.as_bytes()).is_err() {
                self.child = None;
            }
        }
    }
    /// Start the process ahead of time so the first dictation appears instantly.
    pub fn warm(&mut self) {
        if self.child.is_none() {
            let _ = self.spawn();
        }
    }
}
impl Drop for Bar {
    fn drop(&mut self) {
        if let Some((mut child, input)) = self.child.take() {
            drop(input);
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// ---------------------------------------------------------------------------
// Scene

const WIDTH: f64 = 600.0;
const HEIGHT: f64 = 200.0;
const PILL_H: f64 = 56.0;
const PILL_BOTTOM: f64 = HEIGHT - 30.0;
const BARS: usize = 34;

type Rgb = (f64, f64, f64);
const INK: Rgb = (0.165, 0.157, 0.145);
const PAPER: Rgb = (0.945, 0.925, 0.878);
const GREEN: Rgb = (0.012, 0.310, 0.275);
const AMBER: Rgb = (0.941, 0.682, 0.224);
const RED: Rgb = (0.690, 0.235, 0.205);
const WALNUT: Rgb = (0.420, 0.250, 0.140);

#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Hidden,
    Listening { hands_free: bool },
    Thinking,
    Done(String),
    Error(String),
}

/// A damped spring, so size changes overshoot slightly and settle.
#[derive(Clone, Copy, Default)]
struct Spring {
    value: f64,
    speed: f64,
}
impl Spring {
    fn step(&mut self, target: f64, dt: f64, stiffness: f64, damping: f64) {
        // Small fixed steps stay stable after a slow frame.
        let steps = (dt / 0.004).ceil().max(1.0);
        let h = dt / steps;
        for _ in 0..steps as usize {
            self.speed += ((target - self.value) * stiffness - self.speed * damping) * h;
            self.value += self.speed * h;
        }
    }
}

struct Scene {
    mode: Mode,
    /// What is still drawn while fading out.
    shown: Mode,
    now: f64,
    since: f64,
    started: f64,
    width: Spring,
    appear: Spring,
    bubble: f64,
    level: f64,
    target_level: f64,
    history: VecDeque<f64>,
    last_sample: f64,
    text: String,
    /// Characters of `text` typed so far.
    typed: f64,
    /// `text` is a warning rather than the speaker's words.
    warning: bool,
    /// When hands-free will finish for quiet.
    closing: Option<f64>,
    /// The desktop asks for reduced motion.
    still: bool,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            mode: Mode::Hidden,
            shown: Mode::Hidden,
            now: 0.0,
            since: 0.0,
            started: 0.0,
            width: Spring {
                value: 120.0,
                speed: 0.0,
            },
            appear: Spring::default(),
            bubble: 0.0,
            level: 0.0,
            target_level: 0.0,
            history: std::iter::repeat_n(0.0, BARS).collect(),
            last_sample: 0.0,
            text: String::new(),
            typed: 0.0,
            warning: false,
            closing: None,
            still: false,
        }
    }
}

fn smooth(current: f64, target: f64, rate: f64, dt: f64) -> f64 {
    current + (target - current) * (1.0 - (-rate * dt).exp())
}
fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Scene {
    fn apply(&mut self, command: Command) {
        let previous = self.mode.clone();
        match command {
            Command::Listening { hands_free } => {
                if !matches!(self.mode, Mode::Listening { .. }) {
                    self.text.clear();
                    self.typed = 0.0;
                    self.warning = false;
                    self.closing = None;
                    self.history.iter_mut().for_each(|v| *v = 0.0);
                    self.started = self.now;
                }
                self.mode = Mode::Listening { hands_free };
            }
            Command::Level { value } => {
                // Speech RMS is small; a square root spreads it over the bar height.
                self.target_level = (f64::from(value.max(0.0)) * 7.0).sqrt().min(1.0);
            }
            Command::Partial { text } => {
                if matches!(self.mode, Mode::Listening { .. } | Mode::Thinking) {
                    self.typed = self.typed.min(text.chars().count() as f64);
                    self.text = text;
                    self.warning = false;
                }
            }
            Command::Notice { text } => {
                if matches!(self.mode, Mode::Listening { .. }) {
                    self.typed = 0.0;
                    self.warning = !text.is_empty();
                    self.text = text;
                }
            }
            Command::Countdown { seconds } => {
                self.closing = (seconds > 0).then(|| self.now + f64::from(seconds));
            }
            Command::Thinking => self.mode = Mode::Thinking,
            Command::Done { message } => self.mode = Mode::Done(message),
            Command::Error { message } => self.mode = Mode::Error(message),
            Command::Hide => self.mode = Mode::Hidden,
        }
        if previous != self.mode {
            // Latching hands-free is not a new state.
            if !(matches!(previous, Mode::Listening { .. })
                && matches!(self.mode, Mode::Listening { .. }))
            {
                self.since = self.now;
            }
            if self.mode != Mode::Hidden {
                self.shown = self.mode.clone();
            }
        }
    }

    fn target_width(&self) -> f64 {
        match &self.shown {
            Mode::Hidden => 120.0,
            Mode::Listening { hands_free: false } => 320.0,
            Mode::Listening { hands_free: true } => 456.0,
            Mode::Thinking => 180.0,
            Mode::Done(m) => (m.chars().count() as f64 * 9.0 + 76.0).clamp(150.0, 440.0),
            Mode::Error(m) => (m.chars().count() as f64 * 8.4 + 86.0).clamp(200.0, 520.0),
        }
    }

    fn step(&mut self, now: f64) {
        let dt = (now - self.now).clamp(0.0, 0.05);
        self.now = now;
        let age = now - self.since;
        if (matches!(self.mode, Mode::Done(_)) && age > 1.4)
            || (matches!(self.mode, Mode::Error(_)) && age > 3.6)
        {
            self.mode = Mode::Hidden;
        }
        let visible = f64::from(u8::from(self.mode != Mode::Hidden));
        if visible > 0.0 {
            self.appear.step(1.0, dt, 320.0, 24.0);
        } else {
            self.appear.step(0.0, dt, 420.0, 41.0);
        }
        self.width.step(self.target_width(), dt, 300.0, 25.0);
        let has_text = visible > 0.0
            && !self.text.is_empty()
            && matches!(self.mode, Mode::Listening { .. } | Mode::Thinking);
        self.bubble = smooth(self.bubble, f64::from(u8::from(has_text)), 14.0, dt);
        let rate = if self.target_level > self.level {
            30.0
        } else {
            9.0
        };
        self.level = smooth(self.level, self.target_level, rate, dt);
        let length = self.text.chars().count() as f64;
        let speed = ((length - self.typed) / 0.3).max(70.0);
        self.typed = (self.typed + dt * speed).min(length);
        if now - self.last_sample >= 0.045 {
            self.last_sample = now;
            self.history.pop_front();
            self.history.push_back(self.level);
        }
    }

    /// True once the bar has fully faded and the window can be unmapped.
    fn idle(&self) -> bool {
        self.mode == Mode::Hidden && self.appear.value < 0.01 && self.appear.speed.abs() < 0.05
    }

    fn pill(&self) -> (f64, f64, f64, f64) {
        let appear = self.appear.value.max(0.0);
        let width = self.width.value.max(PILL_H) * (0.6 + 0.4 * appear);
        let mut x = (WIDTH - width) / 2.0;
        if matches!(self.shown, Mode::Error(_)) {
            let age = self.now - self.since;
            x += (age * 42.0).sin() * 7.0 * (-age * 7.0).exp();
        }
        let y = PILL_BOTTOM - PILL_H + (1.0 - appear) * 26.0;
        (x, y, width, PILL_H)
    }
}

// ---------------------------------------------------------------------------
// Drawing

fn color(cr: &cairo::Context, (r, g, b): Rgb, a: f64) {
    cr.set_source_rgba(r, g, b, a);
}
fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}
fn layout(cr: &cairo::Context, text: &str, size: f64) -> pango::Layout {
    let layout = pangocairo::functions::create_layout(cr);
    let mut font = pango::FontDescription::from_string("Special Elite, Courier New, monospace");
    font.set_absolute_size(size * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_text(text);
    layout
}
fn show_at(cr: &cairo::Context, layout: &pango::Layout, x: f64, centre_y: f64) {
    let (_, h) = layout.pixel_size();
    cr.move_to(x, centre_y - f64::from(h) / 2.0);
    pangocairo::functions::show_layout(cr, layout);
}

/// Rings of green around the slip that swell with the voice.
fn halo(cr: &cairo::Context, (x, y, w, h): (f64, f64, f64, f64), level: f64) {
    cr.set_line_width(3.0);
    for i in 1..=3 {
        let grow = f64::from(i) * (1.5 + level * 3.5);
        color(cr, GREEN, level * (0.42 - f64::from(i) * 0.11));
        rounded(
            cr,
            x - grow,
            y - grow,
            w + 2.0 * grow,
            h + 2.0 * grow,
            12.0 + grow,
        );
        let _ = cr.stroke();
    }
}

/// A piece of paper lying above the desktop.
fn slip(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    for i in (1..=9).rev() {
        let grow = f64::from(i) * 1.5;
        rounded(
            cr,
            x - grow,
            y - grow + 4.0,
            w + 2.0 * grow,
            h + 2.0 * grow,
            r + grow,
        );
        cr.set_source_rgba(0.10, 0.06, 0.02, 0.006 * (10.0 - f64::from(i)));
        let _ = cr.fill();
    }
    let shade = cairo::LinearGradient::new(0.0, y, 0.0, y + h);
    shade.add_color_stop_rgb(0.0, 0.965, 0.949, 0.906);
    shade.add_color_stop_rgb(1.0, PAPER.0 - 0.02, PAPER.1 - 0.03, PAPER.2 - 0.05);
    rounded(cr, x, y, w, h, r);
    let _ = cr.set_source(&shade);
    let _ = cr.fill_preserve();
    color(cr, INK, 0.22);
    cr.set_line_width(1.0);
    let _ = cr.stroke();
}

/// The walnut carriage with its lamp.
fn carriage(cr: &cairo::Context, x: f64, y: f64, w: f64, lamp: f64, flare: f64) {
    let h = 34.0;
    let wood = cairo::LinearGradient::new(0.0, y, 0.0, y + h);
    wood.add_color_stop_rgb(0.0, 0.58, 0.38, 0.23);
    wood.add_color_stop_rgb(0.5, WALNUT.0, WALNUT.1, WALNUT.2);
    wood.add_color_stop_rgb(1.0, 0.24, 0.13, 0.07);
    rounded(cr, x, y, w, h, h / 2.0);
    let _ = cr.set_source(&wood);
    let _ = cr.fill();
    rounded(cr, x + 4.0, y + 2.0, w - 8.0, 11.0, 6.0);
    cr.set_source_rgba(1.0, 0.95, 0.85, 0.15);
    let _ = cr.fill();
    cr.arc(x + h / 2.0 + 2.0, y + h / 2.0, 6.0 + flare * 7.0, 0.0, TAU);
    color(cr, AMBER, flare * 0.5);
    let _ = cr.fill();
    cr.arc(x + h / 2.0 + 2.0, y + h / 2.0, 4.5, 0.0, TAU);
    color(cr, AMBER, lamp);
    let _ = cr.fill();
}

/// A rubber stamp landing: larger and faint, then pressed home.
fn stamp(cr: &cairo::Context, text: &str, cx: f64, cy: f64, ink: Rgb, age: f64) {
    let landed = ease_out(age / 0.22);
    let scale = 1.0 + (1.0 - landed) * 0.55;
    let text = layout(cr, text, 14.0);
    let (tw, th) = text.pixel_size();
    let (w, h) = (f64::from(tw) + 26.0, f64::from(th) + 12.0);
    let _ = cr.save();
    cr.translate(cx, cy);
    cr.rotate(-0.045);
    cr.scale(scale, scale);
    color(cr, ink, 0.25 + 0.75 * landed);
    cr.set_line_width(2.0);
    rounded(cr, -w / 2.0, -h / 2.0, w, h, 5.0);
    let _ = cr.stroke();
    cr.set_line_width(0.8);
    rounded(cr, -w / 2.0 + 3.0, -h / 2.0 + 3.0, w - 6.0, h - 6.0, 3.0);
    let _ = cr.stroke();
    cr.move_to(-f64::from(tw) / 2.0, -f64::from(th) / 2.0);
    pangocairo::functions::show_layout(cr, &text);
    let _ = cr.restore();
}

fn draw(cr: &cairo::Context, scene: &Scene) {
    let appear = scene.appear.value.clamp(0.0, 1.0);
    if appear < 0.005 {
        return;
    }
    let t = scene.now;
    let age = t - scene.since;
    let (x, y, w, h) = scene.pill();
    let cy = y + h / 2.0;
    cr.push_group();
    if matches!(scene.shown, Mode::Listening { .. }) {
        halo(cr, (x, y, w, h), scene.level);
    }
    slip(cr, x, y, w, h, 12.0);

    let _ = cr.save();
    rounded(cr, x, y, w, h, 12.0);
    cr.clip();
    let fade_in = ease_out(age / 0.18);
    // Each state's contents dissolve in over the slip.
    cr.push_group();
    match &scene.shown {
        Mode::Listening { hands_free } => {
            let pulse = 0.5 + 0.5 * (t * 4.0).sin();
            carriage(
                cr,
                x + 11.0,
                cy - 17.0,
                52.0,
                1.0,
                0.25 + 0.5 * scene.level + 0.25 * pulse,
            );
            // Stop mark on the carriage: clicking the slip finishes.
            rounded(cr, x + 41.0, cy - 5.0, 10.0, 10.0, 2.0);
            cr.set_source_rgba(1.0, 0.96, 0.87, 0.92);
            let _ = cr.fill();

            // Ribbon strikes: the voice, printed in ink. Newest on the right.
            let right_space = if *hands_free { 234.0 } else { 98.0 };
            let (from, to) = (x + 76.0, x + w - right_space);
            let pitch = ((to - from) / BARS as f64).max(1.0);
            cr.set_line_cap(cairo::LineCap::Butt);
            for (i, level) in scene.history.iter().enumerate() {
                let i_f = i as f64;
                let uneven = 0.78 + 0.22 * ((i_f * 12.9898).sin() * 43758.5453).fract().abs();
                let edge = (i_f.min(BARS as f64 - 1.0 - i_f) / 5.0).clamp(0.45, 1.0);
                let ripple = 0.75 + 0.25 * (t * 7.0 - i_f * 0.7).sin();
                let height = (2.5 + level * 30.0 * edge * ripple * uneven).min(32.0);
                color(cr, INK, (0.30 + 0.65 * (i_f / BARS as f64)) * uneven);
                cr.rectangle(
                    from + i_f * pitch,
                    cy - height / 2.0,
                    (pitch * 0.45).max(2.0),
                    height,
                );
                let _ = cr.fill();
            }
            if (t * 2.2).fract() < 0.55 {
                color(cr, INK, 0.9);
                cr.rectangle(to + 2.0, cy + 6.0, 8.0, 3.0);
                let _ = cr.fill();
            }

            let seconds = (t - scene.started).max(0.0) as u64;
            let left = scene.closing.map(|end| (end - t).max(0.0));
            let timer = match left {
                Some(left) => format!("−{}s", left.ceil() as u64),
                None => format!("{}:{:02}", seconds / 60, seconds % 60),
            };
            color(cr, if left.is_some() { RED } else { INK }, 0.85);
            show_at(
                cr,
                &layout(cr, &timer, 14.0),
                x + w - right_space + 18.0,
                cy,
            );
            if let Some(left) = left {
                // The time left, running out along the foot of the slip.
                color(cr, RED, 0.7);
                cr.rectangle(x, y + h - 3.0, w * (left / 10.0).min(1.0), 3.0);
                let _ = cr.fill();
            }
            if *hands_free {
                stamp(cr, "HANDS-FREE", x + w - 106.0, cy, RED, 1.0);
            }
            // Cancel cross.
            let (cx, r) = (x + w - 25.0, 5.0);
            color(cr, INK, 0.65);
            cr.set_line_width(2.0);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.move_to(cx - r, cy - r);
            cr.line_to(cx + r, cy + r);
            cr.move_to(cx + r, cy - r);
            cr.line_to(cx - r, cy + r);
            let _ = cr.stroke();
        }
        Mode::Thinking => {
            // The carriage runs back and forth along its rail.
            color(cr, INK, 0.28);
            cr.rectangle(x + 16.0, cy - 1.0, w - 32.0, 2.0);
            let _ = cr.fill();
            let travel = 0.5 - 0.5 * (age * 5.0).cos();
            // Green ink follows the carriage.
            color(cr, GREEN, 0.75);
            cr.rectangle(x + 16.0, cy - 1.0, travel * (w - 32.0), 2.0);
            let _ = cr.fill();
            carriage(
                cr,
                x + 14.0 + travel * (w - 28.0 - 54.0),
                cy - 17.0,
                54.0,
                (0.6 + 0.4 * (t * 9.0).sin()) * fade_in,
                0.0,
            );
        }
        Mode::Done(message) => {
            // Capitals like a stamp, but seconds keep their small "s".
            let mut words = message.to_uppercase();
            if words.ends_with(" S") {
                words.pop();
                words.push('s');
            }
            // Ink spreads out from where the stamp lands.
            let spread = ((age - 0.16) / 0.45).clamp(0.0, 1.0);
            if !scene.still && spread > 0.0 && spread < 1.0 {
                let grow = ease_out(spread) * 40.0;
                color(cr, GREEN, 0.35 * (1.0 - spread));
                cr.set_line_width(3.0);
                rounded(
                    cr,
                    x + w / 2.0 - 56.0 - grow,
                    cy - 14.0 - grow / 2.0,
                    112.0 + grow * 2.0,
                    28.0 + grow,
                    8.0 + grow / 2.0,
                );
                let _ = cr.stroke();
            }
            stamp(cr, &words, x + w / 2.0, cy, GREEN, age);
        }
        Mode::Error(message) => {
            let text = layout(cr, message, 14.0);
            text.set_width(((w - 66.0).max(40.0) as i32) * pango::SCALE);
            text.set_ellipsize(pango::EllipsizeMode::End);
            stamp(cr, "!", x + 27.0, cy, RED, age);
            color(cr, INK, fade_in);
            show_at(cr, &text, x + 52.0, cy);
        }
        Mode::Hidden => {}
    }
    let _ = cr.pop_group_to_source();
    let _ = cr.paint_with_alpha(if scene.still { 1.0 } else { fade_in });
    let _ = cr.restore();

    // The words, typed onto a sheet above the slip.
    if scene.bubble > 0.01 {
        let typed = scene.typed as usize;
        let sofar: String = scene.text.chars().take(typed).collect();
        let count = sofar.chars().count();
        let mut tail: String = if count > 100 {
            let cut: String = sofar.chars().skip(count - 100).collect();
            format!("…{}", cut.split_once(' ').map_or(cut.as_str(), |p| p.1))
        } else {
            sofar
        };
        tail.push('▌');
        let text = layout(cr, &tail, 16.0);
        let max = 440.0;
        text.set_width((max as i32) * pango::SCALE);
        text.set_wrap(pango::WrapMode::WordChar);
        let (_, th) = text.pixel_size();
        let (bw, bh) = (max + 62.0, f64::from(th) + 22.0);
        let by = y - bh - 12.0 + (1.0 - scene.bubble) * 10.0;
        let bx = (WIDTH - bw) / 2.0;
        cr.push_group();
        slip(cr, bx, by, bw, bh, 4.0);
        color(cr, RED, 0.45);
        cr.rectangle(bx + 30.0, by, 1.0, bh);
        cr.rectangle(bx + 33.0, by, 0.7, bh);
        let _ = cr.fill();
        color(cr, if scene.warning { RED } else { INK }, 0.92);
        cr.move_to(bx + 44.0, by + 11.0);
        pangocairo::functions::show_layout(cr, &text);
        let _ = cr.pop_group_to_source();
        let _ = cr.paint_with_alpha(scene.bubble);
    }

    let _ = cr.pop_group_to_source();
    let _ = cr.paint_with_alpha(appear);
}

/// Render each state to one image, to review the design without a display.
pub fn snapshot(path: &str) -> bool {
    let states: [(&str, bool); 8] = [
        ("listening", false),
        ("hands-free", true),
        ("thinking", false),
        ("done", false),
        ("error", false),
        ("fading", false),
        ("silent", false),
        ("closing", true),
    ];
    let Ok(surface) =
        cairo::ImageSurface::create(cairo::Format::ARgb32, WIDTH as i32 * 2, HEIGHT as i32 * 4)
    else {
        return false;
    };
    let Ok(cr) = cairo::Context::new(&surface) else {
        return false;
    };
    color(&cr, (0.78, 0.80, 0.84), 1.0);
    let _ = cr.paint();
    for (index, (name, hands_free)) in states.into_iter().enumerate() {
        let mut scene = Scene::default();
        scene.apply(Command::Listening { hands_free });
        let mut now = 0.0;
        let mut run = |scene: &mut Scene, seconds: f64, talking: bool| {
            let end = now + seconds;
            while now < end {
                now += 1.0 / 60.0;
                if talking {
                    let v = 0.04 + 0.05 * ((now * 9.0).sin() * (now * 2.3).cos()).abs() as f32;
                    scene.apply(Command::Level { value: v });
                }
                scene.step(now);
            }
        };
        run(&mut scene, 1.6, true);
        match name {
            "listening" => {
                scene.apply(Command::Partial {
                    text: "Can we move the design review to Friday afternoon, and could you send the notes to the whole team before then".into(),
                });
                run(&mut scene, 0.6, true);
            }
            "hands-free" => {}
            "closing" => {
                scene.apply(Command::Countdown { seconds: 8 });
                run(&mut scene, 1.5, false);
            }
            "silent" => {
                scene.apply(Command::Notice {
                    text: "I can't hear you. Is the microphone muted?".into(),
                });
                run(&mut scene, 0.8, false);
            }
            "thinking" => {
                scene.apply(Command::Thinking);
                run(&mut scene, 0.5, false);
            }
            "done" => {
                scene.apply(Command::Done {
                    message: "Typed · 0.25 s".into(),
                });
                run(&mut scene, 0.6, false);
            }
            "error" => {
                scene.apply(Command::Error {
                    message: "Microphone unavailable".into(),
                });
                run(&mut scene, 0.8, false);
            }
            _ => {
                scene.apply(Command::Hide);
                run(&mut scene, 0.06, false);
            }
        }
        let _ = cr.save();
        cr.translate((index % 2) as f64 * WIDTH, (index / 2) as f64 * HEIGHT);
        draw(&cr, &scene);
        color(&cr, INK, 0.6);
        show_at(&cr, &layout(&cr, name, 12.0), 10.0, HEIGHT - 12.0);
        let _ = cr.restore();
    }
    std::fs::File::create(path)
        .ok()
        .is_some_and(|mut f| surface.write_to_png(&mut f).is_ok())
}

// ---------------------------------------------------------------------------
// Child process

#[cfg(not(target_os = "linux"))]
fn override_redirect(_surface: &gdk::Surface, _monitor: &gdk::Rectangle) -> Option<()> {
    None
}

#[cfg(target_os = "linux")]
fn override_redirect(surface: &gdk::Surface, monitor: &gdk::Rectangle) -> Option<()> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{
            ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt, StackMode,
        },
    };
    let x11 = surface.downcast_ref::<gdk4_x11::X11Surface>()?;
    let window = u32::try_from(x11.xid()).ok()?;
    let (connection, _) = x11rb::connect(None).ok()?;
    connection
        .change_window_attributes(
            window,
            &ChangeWindowAttributesAux::new().override_redirect(1),
        )
        .ok()?;
    let scale = surface.scale_factor();
    let x = (monitor.x() + (monitor.width() - WIDTH as i32) / 2) * scale;
    let y = (monitor.y() + monitor.height() - HEIGHT as i32 - 24) * scale;
    connection
        .configure_window(
            window,
            &ConfigureWindowAux::new()
                .x(x)
                .y(y)
                .stack_mode(StackMode::ABOVE),
        )
        .ok()?;
    connection.flush().ok()?;
    // Round trip so the server has applied this before GTK maps the window.
    let _ = connection.get_input_focus().ok()?.reply();
    Some(())
}

pub fn run() -> glib::ExitCode {
    if gtk::init().is_err() {
        return glib::ExitCode::FAILURE;
    }
    let Some(display) = gdk::Display::default() else {
        return glib::ExitCode::FAILURE;
    };
    let css = gtk::CssProvider::new();
    css.load_from_data("window.wtype-bar { background: transparent; box-shadow: none; }");
    gtk::style_context_add_provider_for_display(
        &display,
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let window = gtk::Window::builder()
        .title("Wtype bar")
        .decorated(false)
        .resizable(false)
        .can_focus(false)
        .focus_on_click(false)
        .default_width(WIDTH as i32)
        .default_height(HEIGHT as i32)
        .build();
    window.add_css_class("wtype-bar");
    let area = gtk::DrawingArea::new();
    area.set_content_width(WIDTH as i32);
    area.set_content_height(HEIGHT as i32);
    window.set_child(Some(&area));

    let scene = Rc::new(RefCell::new(Scene {
        still: gtk::Settings::default().is_some_and(|s| !s.is_gtk_enable_animations()),
        ..Scene::default()
    }));
    area.set_draw_func({
        let scene = scene.clone();
        move |_, cr, _, _| draw(cr, &scene.borrow())
    });

    let click = gtk::GestureClick::new();
    click.connect_pressed({
        let scene = scene.clone();
        move |_, _, px, _| {
            let scene = scene.borrow();
            let (x, _, w, _) = scene.pill();
            if let Mode::Listening { .. } = scene.mode {
                let word = if px > x + w - 46.0 { "cancel" } else { "stop" };
                println!("{word}");
                let _ = std::io::stdout().flush();
            }
        }
    });
    area.add_controller(click);

    let (send, commands) = mpsc::channel::<Option<Command>>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(command) = serde_json::from_str(&line) {
                let _ = send.send(Some(command));
            }
        }
        let _ = send.send(None);
    });

    let main_loop = glib::MainLoop::new(None, false);
    let epoch = std::time::Instant::now();
    let mut mapped = false;
    let mut region = (0, 0);
    glib::timeout_add_local(std::time::Duration::from_millis(16), {
        let main_loop = main_loop.clone();
        move || {
            let mut state = scene.borrow_mut();
            let now = epoch.elapsed().as_secs_f64();
            // Advance the clock first so new states start from the current time.
            if state.idle() {
                state.now = now;
            }
            loop {
                match commands.try_recv() {
                    Ok(Some(command)) => state.apply(command),
                    Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                        main_loop.quit();
                        return glib::ControlFlow::Break;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                }
            }
            if !mapped && state.mode == Mode::Hidden {
                return glib::ControlFlow::Continue;
            }
            state.step(now);
            if state.idle() {
                if mapped {
                    drop(state);
                    window.set_visible(false);
                    mapped = false;
                }
                return glib::ControlFlow::Continue;
            }
            let (x, y, w, h) = state.pill();
            drop(state);
            if !mapped {
                let monitor = display
                    .monitors()
                    .item(0)
                    .and_downcast::<gdk::Monitor>()
                    .map(|m| m.geometry());
                WidgetExt::realize(&window);
                if let (Some(surface), Some(monitor)) = (window.surface(), monitor) {
                    override_redirect(&surface, &monitor);
                    window.set_visible(true);
                    override_redirect(&surface, &monitor);
                    mapped = true;
                    region = (0, 0);
                }
            }
            // Only the pill takes clicks; the rest of the window passes them through.
            if (w as i32, y as i32) != region {
                region = (w as i32, y as i32);
                if let Some(surface) = window.surface() {
                    surface.set_input_region(&cairo::Region::create_rectangle(
                        &cairo::RectangleInt::new(x as i32, y as i32, w as i32, h as i32),
                    ));
                }
            }
            area.queue_draw();
            glib::ControlFlow::Continue
        }
    });
    main_loop.run();
    glib::ExitCode::SUCCESS
}
