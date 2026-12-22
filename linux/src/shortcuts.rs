#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    HoldDown,
    HoldUp,
    ToggleDown,
    ToggleUp,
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
