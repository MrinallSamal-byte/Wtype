//! Global shortcuts on Windows and macOS, with the interface of the Linux
//! portal module. Both systems deliver hot keys to the thread that runs the
//! window, so registration and listening happen there.
use crate::shortcuts::{Event, Extra};
use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gtk::glib;
use std::{
    cell::{Cell, RefCell},
    time::Duration,
};
use tokio::sync::oneshot;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bindings {
    pub hold: String,
    pub toggle: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    Binding,
}
impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Global shortcuts could not be started.",
            Self::Binding => "Those keys could not be set; another app may be using them. Choose others under Advanced, then set the shortcut again.",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    Progress(Stage),
    Ready(Bindings),
    Unavailable(Failure),
    Event(Event),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Session,
}
impl Stage {
    pub fn message(self) -> &'static str {
        "Setting the shortcuts…"
    }
}

struct Registration {
    manager: GlobalHotKeyManager,
    keys: Vec<HotKey>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.manager.unregister_all(&self.keys);
    }
}
thread_local! {
    static CURRENT: RefCell<Option<Registration>> = const { RefCell::new(None) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

/// "CTRL+space" and "LOGO+z", as the settings write them.
fn parse(trigger: &str) -> Option<HotKey> {
    trigger
        .split('+')
        .map(|key| match key {
            "LOGO" => "SUPER",
            "grave" => "Backquote",
            "apostrophe" => "Quote",
            "Return" => "Enter",
            "BackSpace" => "Backspace",
            "Prior" => "PageUp",
            "Next" => "PageDown",
            "Up" => "ArrowUp",
            "Down" => "ArrowDown",
            "Left" => "ArrowLeft",
            "Right" => "ArrowRight",
            other => other,
        })
        .collect::<Vec<_>>()
        .join("+")
        .parse()
        .ok()
}
/// The same keys as they are printed on this system's keyboard.
fn label(trigger: &str) -> String {
    trigger
        .split('+')
        .map(|key| match key.trim().to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => "Ctrl".into(),
            "ALT" if cfg!(target_os = "macos") => "Option".into(),
            "LOGO" | "SUPER" if cfg!(target_os = "macos") => "Command".into(),
            "LOGO" | "SUPER" => "Win".into(),
            "SPACE" => "Space".into(),
            other => {
                let mut letters = other.chars();
                letters.next().map_or_else(String::new, |first| {
                    first.to_string() + &letters.as_str().to_ascii_lowercase()
                })
            }
        })
        .collect::<Vec<String>>()
        .join("+")
}

/// Hold first, then hands-free, then the extras in the order given.
fn register(triggers: &[&str]) -> Result<Vec<HotKey>, Failure> {
    let keys = triggers
        .iter()
        .map(|trigger| parse(trigger).ok_or(Failure::Binding))
        .collect::<Result<Vec<_>, _>>()?;
    let manager = GlobalHotKeyManager::new().map_err(|_| Failure::Unavailable)?;
    let registration = Registration {
        manager,
        keys: keys.clone(),
    };
    registration
        .manager
        .register_all(&keys)
        .map_err(|_| Failure::Binding)?;
    CURRENT.with(|current| *current.borrow_mut() = Some(registration));
    Ok(keys)
}

/// Register the shortcuts until the returned handle is used or dropped. Call on
/// the thread that runs the window.
pub fn start(
    hold: String,
    toggle: String,
    extras: Vec<(Extra, String)>,
    notify: impl Fn(Notice) + Send + 'static,
) -> oneshot::Sender<()> {
    let (stop, mut cancel) = oneshot::channel::<()>();
    // Let go of the previous keys first, or they count as taken.
    CURRENT.with(|current| current.borrow_mut().take());
    let generation = GENERATION.with(|g| {
        g.set(g.get() + 1);
        g.get()
    });
    let mut triggers = vec![hold.as_str(), toggle.as_str()];
    triggers.extend(extras.iter().map(|(_, keys)| keys.as_str()));
    let keys = match register(&triggers) {
        Ok(keys) => keys,
        Err(failure) => {
            notify(Notice::Unavailable(failure));
            return stop;
        }
    };
    notify(Notice::Ready(Bindings {
        hold: label(&hold),
        toggle: label(&toggle),
    }));
    glib::timeout_add_local(Duration::from_millis(10), move || {
        let current = GENERATION.with(Cell::get) == generation;
        if !current || !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
            if current {
                CURRENT.with(|registration| registration.borrow_mut().take());
            }
            return glib::ControlFlow::Break;
        }
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            let pressed = event.state == HotKeyState::Pressed;
            let event = if event.id == keys[0].id() {
                if pressed {
                    Event::HoldDown
                } else {
                    Event::HoldUp
                }
            } else if event.id == keys[1].id() {
                if pressed {
                    Event::ToggleDown
                } else {
                    Event::ToggleUp
                }
            } else {
                let extra = keys[2..]
                    .iter()
                    .position(|key| key.id() == event.id)
                    .map(|i| extras[i].0);
                match extra {
                    Some(extra) if pressed => Event::Pressed(extra),
                    _ => continue,
                }
            };
            notify(Notice::Event(event));
        }
        glib::ControlFlow::Continue
    });
    stop
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_default_shortcuts_can_be_registered_on_this_system() {
        let config = crate::config::Config::default();
        let hold = parse(&config.hold_shortcut).expect("hold shortcut");
        let toggle = parse(&config.toggle_shortcut).expect("hands-free shortcut");
        assert_ne!(hold.id(), toggle.id());
        assert!(label(&config.hold_shortcut).contains('+'));
    }
    #[test]
    fn every_recorded_key_name_is_understood() {
        for key in [
            "a",
            "7",
            "F9",
            "space",
            "Return",
            "Tab",
            "BackSpace",
            "Delete",
            "Insert",
            "Home",
            "End",
            "Prior",
            "Next",
            "Left",
            "Right",
            "Up",
            "Down",
            "grave",
            "minus",
            "equal",
            "comma",
            "period",
            "slash",
            "semicolon",
            "apostrophe",
            "bracketleft",
            "bracketright",
        ] {
            let trigger = crate::shortcuts::recorded(true, false, false, false, key).unwrap();
            assert!(parse(&trigger).is_some(), "{trigger}");
        }
    }
}
