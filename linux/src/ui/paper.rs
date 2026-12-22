//! The sheet of paper, and the words being typed onto it.

use gtk::{cairo, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The writing area grows with the text between these heights, then scrolls.
const SHORTEST: i32 = 150;
const TALLEST: i32 = 280;

/// False when the user has asked the desktop to reduce motion.
pub fn animations() -> bool {
    gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
}

/// Repeatable speckle positions, so the grain does not shimmer on redraw.
fn noise(seed: u32) -> f64 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    f64::from(x & 0xFFFF) / 65535.0
}

/// Cream paper with grain, a double red margin rule and a lifted edge.
fn draw_sheet(cr: &cairo::Context, width: f64, height: f64, margin: bool) {
    let inset = 10.0;
    let (x, y) = (inset, 4.0);
    let (w, h) = (width - inset * 2.0, height - 16.0);
    for i in (1..=8).rev() {
        let grow = f64::from(i);
        cr.rectangle(x - grow, y - grow + 4.0, w + grow * 2.0, h + grow * 2.0);
        cr.set_source_rgba(0.12, 0.08, 0.04, 0.012 * (9.0 - grow));
        let _ = cr.fill();
    }
    let shade = cairo::LinearGradient::new(0.0, y, 0.0, y + h);
    shade.add_color_stop_rgb(0.0, 0.945, 0.925, 0.878);
    shade.add_color_stop_rgb(1.0, 0.906, 0.878, 0.820);
    cr.rectangle(x, y, w, h);
    let _ = cr.set_source(&shade);
    let _ = cr.fill();
    let specks = ((w * h) / 2600.0) as u32;
    for i in 0..specks {
        let px = x + noise(i * 3) * w;
        let py = y + noise(i * 3 + 1) * h;
        let strength = noise(i * 3 + 2);
        cr.rectangle(px, py, 1.0 + strength, 1.0);
        cr.set_source_rgba(0.30, 0.22, 0.12, 0.05 + strength * 0.13);
        let _ = cr.fill();
    }
    if margin {
        for (dx, alpha, weight) in [(46.0, 0.45, 1.0), (50.0, 0.25, 0.8)] {
            cr.rectangle(x + dx, y, weight, h);
            cr.set_source_rgba(0.75, 0.30, 0.30, alpha);
            let _ = cr.fill();
        }
    }
}

/// Put any widget on a sheet of paper.
pub fn sheet(content: &impl IsA<gtk::Widget>, margin: bool) -> gtk::Overlay {
    let background = gtk::DrawingArea::new();
    background.set_draw_func(move |_, cr, w, h| draw_sheet(cr, f64::from(w), f64::from(h), margin));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&background));
    overlay.add_overlay(content);
    // The paper grows with what is written on it.
    overlay.set_measure_overlay(content, true);
    overlay.add_css_class("sheet");
    overlay
}

#[derive(Default)]
struct Typing {
    target: Vec<char>,
    shown: usize,
    /// Characters still owed to the animation, carried between frames.
    owed: f64,
    last: i64,
    draft: bool,
}

/// Text that arrives the way a typewriter would put it down.
#[derive(Clone)]
pub struct Page {
    pub widget: gtk::ScrolledWindow,
    label: gtk::Label,
    state: Rc<RefCell<Typing>>,
    ticking: Rc<Cell<bool>>,
    placeholder: Rc<RefCell<String>>,
}
impl Page {
    pub fn new(placeholder: &str) -> Self {
        let label = gtk::Label::new(Some(placeholder));
        label.set_wrap(true);
        label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        label.set_xalign(0.0);
        label.set_yalign(0.0);
        label.set_selectable(true);
        label.set_can_focus(false);
        label.set_max_width_chars(48);
        label.add_css_class("typed");
        label.add_css_class("hint");
        let widget = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(SHORTEST)
            .max_content_height(TALLEST)
            .child(&label)
            .build();
        Self {
            widget,
            label,
            state: Rc::default(),
            ticking: Rc::default(),
            placeholder: Rc::new(RefCell::new(placeholder.to_owned())),
        }
    }

    /// The complete text, even while it is still being typed out.
    pub fn text(&self) -> String {
        self.state.borrow().target.iter().collect()
    }

    /// The words the person has highlighted, if any.
    pub fn selection(&self) -> Option<String> {
        let (from, to) = self.label.selection_bounds()?;
        let (from, to) = (from.min(to) as usize, from.max(to) as usize);
        (to > from).then(|| {
            self.label
                .text()
                .chars()
                .skip(from)
                .take(to - from)
                .collect()
        })
    }

    pub fn set_placeholder(&self, text: &str) {
        if *self.placeholder.borrow() == text {
            return;
        }
        *self.placeholder.borrow_mut() = text.to_owned();
        if self.state.borrow().target.is_empty() {
            self.label.set_text(text);
        }
    }

    /// Type `text`. A draft is still being heard and prints in lighter ink.
    pub fn write(&self, text: &str, draft: bool) {
        {
            let mut s = self.state.borrow_mut();
            let next: Vec<char> = text.chars().collect();
            // Revised words change in place and only new ones are typed. The
            // tidied final text simply settles over the draft.
            s.shown = if !draft && s.shown > 0 {
                next.len()
            } else {
                s.shown.min(next.len())
            };
            s.target = next;
            s.draft = draft;
            if !animations() {
                s.shown = s.target.len();
            }
        }
        self.label.remove_css_class("hint");
        if draft {
            self.label.add_css_class("draft");
        } else {
            self.label.remove_css_class("draft");
        }
        self.render();
        if !self.ticking.replace(true) {
            self.state.borrow_mut().last = 0;
            let page = self.clone();
            self.label.add_tick_callback(move |_, clock| {
                let done = {
                    let mut s = page.state.borrow_mut();
                    let now = clock.frame_time();
                    let dt = if s.last == 0 {
                        0.016
                    } else {
                        ((now - s.last) as f64 / 1e6).min(0.05)
                    };
                    s.last = now;
                    let left = s.target.len() - s.shown;
                    // Typing speed rises with the backlog: never more than ~0.6 s behind.
                    s.owed += dt * (left as f64 / 0.35).max(70.0);
                    let step = (s.owed as usize).min(left);
                    s.owed -= step as f64;
                    s.shown += step;
                    s.shown >= s.target.len()
                };
                page.render();
                if done {
                    page.ticking.set(false);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        }
    }

    pub fn clear(&self) {
        *self.state.borrow_mut() = Typing::default();
        self.label.remove_css_class("draft");
        self.label.add_css_class("hint");
        self.label.set_text(&self.placeholder.borrow());
        self.fit();
    }

    /// Ask for the height the text needs at the width it really has. Left to
    /// itself the scroller reports too little and long text spills off the sheet.
    fn fit(&self) {
        let width = self.widget.width();
        if width > 0 {
            let (_, needed, _, _) = self.label.measure(gtk::Orientation::Vertical, width);
            self.widget
                .set_min_content_height(needed.clamp(SHORTEST, TALLEST));
        }
    }

    fn render(&self) {
        let s = self.state.borrow();
        let mut shown: String = s.target[..s.shown].iter().collect();
        if s.shown < s.target.len() || s.draft {
            shown.push('▌');
        }
        self.label.set_text(&shown);
        drop(s);
        self.fit();
        // Follow the newest line.
        let adjustment = self.widget.vadjustment();
        adjustment.set_value(adjustment.upper());
    }
}
