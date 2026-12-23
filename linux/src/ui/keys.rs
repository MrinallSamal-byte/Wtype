//! The dictation shortcut, shown as the physical keys to press.

use gtk::{gdk, glib, prelude::*};
use std::cell::RefCell;
use std::{cell::Cell, rc::Rc};
use wtype_voice::shortcuts::recorded;

pub struct Keycaps {
    pub row: gtk::Box,
    keys: gtk::Box,
    before: gtk::Label,
    after: gtk::Label,
    current: RefCell<Vec<String>>,
}
impl Keycaps {
    pub fn new() -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.set_halign(gtk::Align::Center);
        let before = gtk::Label::new(None);
        let after = gtk::Label::new(None);
        before.add_css_class("legend");
        after.add_css_class("legend");
        let keys = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        row.append(&before);
        row.append(&keys);
        row.append(&after);
        Self {
            row,
            keys,
            before,
            after,
            current: RefCell::default(),
        }
    }
    /// An empty list shows only the sentence in `before`.
    pub fn show(&self, before: &str, names: &[String], after: &str) {
        if self.before.text() != before {
            self.before.set_text(before);
        }
        if self.after.text() != after {
            self.after.set_text(after);
        }
        if *self.current.borrow() == names {
            return;
        }
        while let Some(child) = self.keys.first_child() {
            self.keys.remove(&child);
        }
        for name in names {
            let key = gtk::Label::new(Some(name));
            key.add_css_class("key");
            self.keys.append(&key);
        }
        *self.current.borrow_mut() = names.to_vec();
    }
    /// Push the keys down while they are doing their job.
    pub fn press(&self, down: bool) {
        let mut child = self.keys.first_child();
        while let Some(key) = child {
            if down {
                key.add_css_class("down");
            } else {
                key.remove_css_class("down");
            }
            child = key.next_sibling();
        }
    }
}

/// A button that writes the next key combination pressed into `entry`. Esc
/// leaves it as it was.
pub fn recorder(entry: &gtk::Entry) -> gtk::Button {
    let button = gtk::Button::with_label("Record");
    button.add_css_class("stamp");
    button.set_valign(gtk::Align::Center);
    // Wide enough for either label, so the row does not shift.
    button.set_width_request(130);
    let waiting = Rc::new(Cell::new(false));
    button.connect_clicked({
        let waiting = waiting.clone();
        move |button| {
            waiting.set(true);
            button.set_label("Press keys…");
            button.grab_focus();
        }
    });
    let finish = {
        let waiting = waiting.clone();
        move |button: &gtk::Button| {
            waiting.set(false);
            button.set_label("Record");
        }
    };
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed({
        let (waiting, entry, button, finish) = (
            waiting.clone(),
            entry.clone(),
            button.downgrade(),
            finish.clone(),
        );
        move |_, key, _, state| {
            let Some(button) = button.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if !waiting.get() {
                return glib::Propagation::Proceed;
            }
            if key == gdk::Key::Escape {
                finish(&button);
                return glib::Propagation::Stop;
            }
            let held = |mask| state.contains(mask);
            let combination = key.name().and_then(|name| {
                recorded(
                    held(gdk::ModifierType::CONTROL_MASK),
                    held(gdk::ModifierType::ALT_MASK),
                    held(gdk::ModifierType::SHIFT_MASK),
                    // The Command key arrives as Meta on macOS.
                    held(gdk::ModifierType::SUPER_MASK) || held(gdk::ModifierType::META_MASK),
                    &name,
                )
            });
            if let Some(combination) = combination {
                entry.set_text(&combination);
                finish(&button);
            }
            // Nothing else should act on keys pressed while recording.
            glib::Propagation::Stop
        }
    });
    button.add_controller(keys);
    let focus = gtk::EventControllerFocus::new();
    focus.connect_leave({
        let button = button.downgrade();
        move |_| {
            if let Some(button) = button.upgrade() {
                finish(&button);
            }
        }
    });
    button.add_controller(focus);
    button
}
