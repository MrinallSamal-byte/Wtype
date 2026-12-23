//! The record button: a walnut carriage on a chrome rail. It moves along as you
//! speak, strikes with your voice and returns when the line is finished.

use super::paper::animations;
use gtk::{cairo, glib, pango, prelude::*};
use std::{
    cell::RefCell,
    f64::consts::{PI, TAU},
    rc::Rc,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Mood {
    #[default]
    Idle,
    Listening,
    Thinking,
    Done,
}

const WIDTH: f64 = 132.0;
const HEIGHT: f64 = 44.0;
const HOME: f64 = 34.0;
/// Bars of recent voice drawn either side of the carriage.
const TRAIL: usize = 20;

#[derive(Default)]
struct Scene {
    mood: Mood,
    since: f64,
    now: f64,
    level: f64,
    target: f64,
    /// Carriage position and speed; a spring, so it settles like metal.
    x: f64,
    speed: f64,
    travelled: f64,
    hover: bool,
    /// How far the carriage has risen under the pointer, 0 to 1.
    lift: f64,
    /// Recent voice levels, newest first.
    trail: [f64; TRAIL],
    sampled: f64,
}

#[derive(Clone)]
pub struct Carriage {
    pub button: gtk::Button,
    area: gtk::DrawingArea,
    scene: Rc<RefCell<Scene>>,
}
impl Carriage {
    pub fn new() -> Self {
        let scene = Rc::new(RefCell::new(Scene {
            x: HOME,
            ..Scene::default()
        }));
        let area = gtk::DrawingArea::new();
        area.set_content_height(92);
        area.set_hexpand(true);
        area.set_draw_func({
            let scene = scene.clone();
            move |_, cr, w, _| draw(cr, f64::from(w), &scene.borrow())
        });
        area.add_tick_callback({
            let scene = scene.clone();
            move |area, clock| {
                let now = clock.frame_time() as f64 / 1e6;
                let mut s = scene.borrow_mut();
                let dt = (now - s.now).clamp(0.0, 0.05);
                s.now = now;
                let rate = if s.target > s.level { 28.0 } else { 8.0 };
                s.level += (s.target - s.level) * (1.0 - (-rate * dt).exp());
                let raised = f64::from(u8::from(s.hover && s.mood == Mood::Idle));
                s.lift += (raised - s.lift) * (1.0 - (-14.0 * dt).exp());
                if now - s.sampled >= 0.045 {
                    s.sampled = now;
                    s.trail.rotate_right(1);
                    s.trail[0] = s.level;
                }
                if s.mood == Mood::Done && now - s.since > 1.8 {
                    s.mood = Mood::Idle;
                    s.since = now;
                }
                let span = (f64::from(area.width()) - WIDTH - HOME * 2.0).max(1.0);
                if s.mood == Mood::Listening {
                    // Voice drives the carriage; silence leaves it where it is.
                    let drive = if s.level > 0.12 { 55.0 } else { 0.0 };
                    s.travelled += dt * drive;
                    if s.travelled > span {
                        s.travelled = 0.0;
                    }
                }
                let goal = HOME
                    + if s.mood == Mood::Listening {
                        s.travelled
                    } else {
                        0.0
                    };
                if animations() {
                    for _ in 0..4 {
                        let h = dt / 4.0;
                        s.speed += ((goal - s.x) * 190.0 - s.speed * 21.0) * h;
                        s.x += s.speed * h;
                    }
                } else {
                    s.x = goal;
                }
                drop(s);
                if area.is_mapped() {
                    area.queue_draw();
                }
                glib::ControlFlow::Continue
            }
        });
        let button = gtk::Button::builder().child(&area).build();
        button.add_css_class("rail");
        button.update_property(&[gtk::accessible::Property::Label("Start or stop dictation")]);
        let hover = gtk::EventControllerMotion::new();
        hover.connect_enter({
            let scene = scene.clone();
            move |_, _, _| scene.borrow_mut().hover = true
        });
        hover.connect_leave({
            let scene = scene.clone();
            move |_| scene.borrow_mut().hover = false
        });
        button.add_controller(hover);
        button.set_cursor_from_name(Some("pointer"));
        Self {
            button,
            area,
            scene,
        }
    }
    pub fn set(&self, mood: Mood) {
        let mut s = self.scene.borrow_mut();
        if s.mood != mood {
            if mood == Mood::Listening {
                s.travelled = 0.0;
                s.trail = [0.0; TRAIL];
            }
            s.mood = mood;
            s.since = s.now;
            s.target = 0.0;
        }
        self.area.queue_draw();
    }
    pub fn level(&self, rms: f32) {
        self.scene.borrow_mut().target = (f64::from(rms.max(0.0)) * 7.0).sqrt().min(1.0);
    }
}

fn rounded(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn ease_out(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// An outline that leaves the carriage and fades, to mark a start or finish.
fn ripple(cr: &cairo::Context, x: f64, y: f64, age: f64, (r, g, b): (f64, f64, f64)) {
    let progress = (age / 0.55).clamp(0.0, 1.0);
    if progress >= 1.0 {
        return;
    }
    let grow = ease_out(progress) * 15.0;
    cr.set_source_rgba(r, g, b, 0.55 * (1.0 - progress));
    cr.set_line_width(2.5);
    rounded(
        cr,
        x - grow,
        y - grow,
        WIDTH + 2.0 * grow,
        HEIGHT + 2.0 * grow,
        HEIGHT / 2.0 + grow,
    );
    let _ = cr.stroke();
}

fn draw(cr: &cairo::Context, width: f64, s: &Scene) {
    let rail = 58.0;
    let age = s.now - s.since;
    // Chrome rail: a dark edge, a bright face and a highlight.
    let chrome = cairo::LinearGradient::new(0.0, rail - 4.0, 0.0, rail + 5.0);
    for (at, v) in [
        (0.0, 0.42),
        (0.3, 0.93),
        (0.55, 0.66),
        (0.8, 0.80),
        (1.0, 0.34),
    ] {
        chrome.add_color_stop_rgb(at, v, v, v * 0.98);
    }
    cr.rectangle(0.0, rail - 4.0, width, 9.0);
    let _ = cr.set_source(&chrome);
    let _ = cr.fill();

    let x = s.x.round();
    let y = rail - HEIGHT / 2.0 - s.lift * 2.5;
    let moving = animations();

    // The voice, inked along the rail and fading as it gets older.
    if s.mood == Mood::Listening {
        for (i, level) in s.trail.iter().enumerate() {
            let step = i as f64;
            let height = 3.0 + level * 30.0;
            let fade = 1.0 - step / TRAIL as f64;
            cr.set_source_rgba(0.012, 0.31, 0.275, 0.8 * fade);
            for bar in [x - 12.0 - step * 7.0, x + WIDTH + 9.0 + step * 7.0] {
                rounded(cr, bar, rail + 0.5 - height / 2.0, 3.0, height, 1.5);
                let _ = cr.fill();
            }
        }
    }
    if moving && s.mood == Mood::Listening {
        ripple(cr, x, y, age, (0.012, 0.31, 0.275));
    }
    if moving && s.mood == Mood::Done {
        ripple(cr, x, y, age, (0.94, 0.68, 0.22));
    }

    // The type bar above the carriage strikes with the voice.
    if s.mood == Mood::Listening {
        let cx = x + WIDTH / 2.0;
        let strike = s.level * (0.5 + 0.5 * (s.now * 38.0).sin().abs()) * 12.0;
        let top = y - 24.0 + strike;
        cr.set_source_rgba(0.55, 0.55, 0.56, 1.0);
        cr.set_line_width(3.5);
        cr.move_to(cx, top + 2.0);
        cr.line_to(cx, top + 15.0);
        let _ = cr.stroke();
        cr.set_source_rgb(0.17, 0.16, 0.15);
        cr.set_line_width(3.0);
        for edge in [top, top + 16.0] {
            cr.move_to(cx - 8.0, edge);
            cr.line_to(cx + 8.0, edge);
        }
        let _ = cr.stroke();
    }

    // Shadow, then the walnut body with its grain.
    for i in (1..=5).rev() {
        let g = f64::from(i);
        rounded(
            cr,
            x - g,
            y - g + 5.0 + s.lift * 2.0,
            WIDTH + 2.0 * g,
            HEIGHT + 2.0 * g,
            HEIGHT / 2.0 + g,
        );
        cr.set_source_rgba(0.1, 0.05, 0.02, 0.05);
        let _ = cr.fill();
    }
    let wood = cairo::LinearGradient::new(0.0, y, 0.0, y + HEIGHT);
    wood.add_color_stop_rgb(0.0, 0.58, 0.38, 0.23);
    wood.add_color_stop_rgb(0.45, 0.42, 0.25, 0.14);
    wood.add_color_stop_rgb(1.0, 0.24, 0.13, 0.07);
    rounded(cr, x, y, WIDTH, HEIGHT, HEIGHT / 2.0);
    let _ = cr.set_source(&wood);
    let _ = cr.fill_preserve();
    let _ = cr.save();
    cr.clip();
    cr.set_line_width(1.0);
    for i in 0..9 {
        let gy = y + 4.0 + f64::from(i) * 4.6;
        cr.set_source_rgba(0.12, 0.06, 0.02, 0.22 - f64::from(i % 3) * 0.05);
        cr.move_to(x, gy);
        cr.curve_to(x + 40.0, gy - 3.0, x + 80.0, gy + 3.5, x + WIDTH, gy - 1.0);
        let _ = cr.stroke();
    }
    if moving && s.mood == Mood::Thinking {
        let at = x - 50.0 + (age * 0.9).fract() * (WIDTH + 100.0);
        let sheen = cairo::LinearGradient::new(at - 34.0, y, at + 34.0, y + 14.0);
        for (stop, alpha) in [(0.0, 0.0), (0.5, 0.28), (1.0, 0.0)] {
            sheen.add_color_stop_rgba(stop, 1.0, 0.93, 0.78, alpha);
        }
        cr.rectangle(x, y, WIDTH, HEIGHT);
        let _ = cr.set_source(&sheen);
        let _ = cr.fill();
    }
    let _ = cr.restore();
    rounded(cr, x + 4.0, y + 2.5, WIDTH - 8.0, HEIGHT * 0.36, 8.0);
    cr.set_source_rgba(1.0, 0.95, 0.85, 0.14);
    let _ = cr.fill();

    // Lamp: dim at rest, lit while listening, blinking while thinking.
    let (lx, ly) = (x + 25.0, y + HEIGHT / 2.0);
    let (glow, core) = match s.mood {
        Mood::Listening => (0.35 + s.level * 0.6, 1.0),
        Mood::Thinking => (0.0, 0.45 + 0.55 * (s.now * 9.0).sin().max(0.0)),
        Mood::Done => ((1.0 - age / 1.2).max(0.0), 1.0),
        // The lamp breathes at rest, and brightens under the pointer.
        Mood::Idle if moving => (0.14 + 0.12 * (s.now * 1.8).sin() + 0.4 * s.lift, 0.85),
        Mood::Idle => (0.12, 0.8),
    };
    cr.arc(lx, ly, 9.0 + s.level * 9.0, 0.0, TAU);
    cr.set_source_rgba(0.94, 0.68, 0.22, glow * 0.55);
    let _ = cr.fill();
    if s.mood == Mood::Done {
        tick_mark(cr, lx, ly, if moving { ease_out(age / 0.3) } else { 1.0 });
    } else {
        cr.arc(lx, ly, 5.0, 0.0, TAU);
        cr.set_source_rgba(0.98, 0.72, 0.24, core);
        let _ = cr.fill();
    }

    let word = match s.mood {
        Mood::Idle => "Speak",
        Mood::Listening => "Finish",
        Mood::Thinking => "Typing…",
        Mood::Done => "Typed",
    };
    let layout = pangocairo::functions::create_layout(cr);
    let mut font = pango::FontDescription::from_string("EB Garamond, Georgia, serif");
    font.set_absolute_size(21.0 * f64::from(pango::SCALE));
    font.set_weight(pango::Weight::Semibold);
    layout.set_font_description(Some(&font));
    layout.set_text(word);
    let (tw, th) = layout.pixel_size();
    cr.move_to(
        x + 40.0 + (WIDTH - 48.0 - f64::from(tw)) / 2.0,
        y + (HEIGHT - f64::from(th)) / 2.0 - 1.0,
    );
    // A new word settles in rather than snapping into place.
    let settled = if moving { ease_out(age / 0.22) } else { 1.0 };
    cr.rel_move_to(0.0, (1.0 - settled) * 5.0);
    cr.set_source_rgba(1.0, 0.96, 0.87, settled);
    pangocairo::functions::show_layout(cr, &layout);
}

/// A tick drawn stroke by stroke where the lamp was.
fn tick_mark(cr: &cairo::Context, cx: f64, cy: f64, progress: f64) {
    let points = [(-7.0, 0.0), (-2.0, 5.0), (8.0, -6.0)];
    let first = (progress / 0.4).min(1.0);
    let second = ((progress - 0.4) / 0.6).clamp(0.0, 1.0);
    let between = |a: (f64, f64), b: (f64, f64), t: f64| {
        (cx + a.0 + (b.0 - a.0) * t, cy + a.1 + (b.1 - a.1) * t)
    };
    cr.set_source_rgb(0.98, 0.72, 0.24);
    cr.set_line_width(3.0);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.move_to(cx + points[0].0, cy + points[0].1);
    let (x, y) = between(points[0], points[1], first);
    cr.line_to(x, y);
    if second > 0.0 {
        let (x, y) = between(points[1], points[2], second);
        cr.line_to(x, y);
    }
    let _ = cr.stroke();
}
