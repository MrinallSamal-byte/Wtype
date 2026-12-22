//! The dictation shortcut, shown as the physical keys to press.

use gtk::prelude::*;
use std::cell::RefCell;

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
