#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    HoldDown,
    HoldUp,
    ToggleDown,
    ToggleUp,
    /// An extra shortcut the person chose was pressed.
    Pressed(Extra),
}
/// Actions that have no shortcut until the person records one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    PasteLast,
    Cancel,
    EditSelection,
}
impl Extra {
    pub const ALL: [Self; 3] = [Self::PasteLast, Self::Cancel, Self::EditSelection];
    /// The name the desktop knows the shortcut by.
    pub fn id(self) -> &'static str {
        match self {
            Self::PasteLast => "paste",
            Self::Cancel => "cancel",
            Self::EditSelection => "edit",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::PasteLast => "Paste last dictation",
            Self::Cancel => "Cancel dictation",
            Self::EditSelection => "Edit highlighted text by voice",
        }
    }
}

/// Keys that may be used on their own, without Ctrl, Alt, Shift or Super.
fn is_function_key(key: &str) -> bool {
    key.strip_prefix('F')
        .is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)))
}

/// The setting for a key pressed while some modifiers are held, such as
/// "CTRL+ALT+space". `key` is the toolkit's name for it. `None` for keys that
/// cannot make a shortcut, including a letter with no modifier, which would be
/// taken away from every other app.
pub fn recorded(ctrl: bool, alt: bool, shift: bool, logo: bool, key: &str) -> Option<String> {
    const NAMED: [&str; 24] = [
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
    ];
    let single = key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric());
    let key = if single {
        key.to_ascii_lowercase()
    } else if NAMED.contains(&key) || is_function_key(key) {
        key.to_owned()
    } else {
        return None;
    };
    // Shift alone only types a capital.
    if !(ctrl || alt || logo || is_function_key(&key)) {
        return None;
    }
    let mut parts: Vec<&str> = [
        (ctrl, "CTRL"),
        (alt, "ALT"),
        (shift, "SHIFT"),
        (logo, "LOGO"),
    ]
    .into_iter()
    .filter_map(|(held, name)| held.then_some(name))
    .collect();
    parts.push(&key);
    Some(parts.join("+"))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
}
#[derive(Default)]
pub struct Session {
    holding: bool,
    hold_down: bool,
    toggled: bool,
    toggle_down: bool,
    /// Hands-free started by a quick tap of the hold key.
    latched: bool,
}
impl Session {
    pub fn event(&mut self, event: Event, busy: bool) -> Option<Action> {
        use Event::*;
        match event {
            ToggleUp => {
                self.toggle_down = false;
                None
            }
            ToggleDown if !self.toggle_down => {
                self.toggle_down = true;
                if busy {
                    return None;
                }
                if self.toggled {
                    self.toggled = false;
                    self.holding = false;
                    Some(Action::Stop)
                } else if self.holding {
                    self.toggled = true;
                    self.holding = false;
                    None
                } else {
                    self.toggled = true;
                    Some(Action::Start)
                }
            }
            HoldDown if !self.hold_down => {
                self.hold_down = true;
                if self.latched && self.toggled && !busy {
                    self.latched = false;
                    self.toggled = false;
                    return Some(Action::Stop);
                }
                if busy || self.holding || self.toggled {
                    return None;
                }
                self.holding = true;
                Some(Action::Start)
            }
            HoldUp => {
                self.hold_down = false;
                if self.holding {
                    self.holding = false;
                    Some(Action::Stop)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
    pub fn begin_manual(&mut self) {
        self.holding = false;
        self.toggled = true;
    }
    /// The current recording belongs to a held key.
    pub fn holding(&self) -> bool {
        self.holding
    }
    /// The hold key was only tapped: keep recording until it is pressed again.
    pub fn latch(&mut self) {
        self.holding = false;
        self.toggled = true;
        self.latched = true;
    }
    /// End a recording without treating a held key's autorepeat as a new press.
    pub fn reset(&mut self) {
        self.holding = false;
        self.toggled = false;
        self.latched = false;
    }
    /// The old portal can no longer deliver releases; a new session starts fresh.
    pub fn disconnect(&mut self) {
        *self = Self::default();
    }
}

/// The keys in a desktop's description of a shortcut, such as "Ctrl+Alt+Space"
/// or "Press <Control><Alt>space".
pub fn key_names(description: &str) -> Vec<String> {
    let text = description
        .trim()
        .trim_start_matches("Press ")
        .replace('<', "")
        .replace('>', "+");
    text.split('+')
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(|key| match key.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "primary" => "Ctrl".into(),
            "alt" => "Alt".into(),
            "shift" => "Shift".into(),
            "super" | "logo" | "meta" => "Super".into(),
            _ => {
                let mut letters = key.chars();
                letters
                    .next()
                    .map(|first| first.to_uppercase().chain(letters).collect())
                    .unwrap_or_default()
            }
        })
        .collect()
}
