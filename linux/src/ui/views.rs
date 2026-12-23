//! Widget construction only. Behaviour lives in the parent module.

use super::{
    carriage::Carriage,
    keys::{recorder, Keycaps},
    paper::{self, Page},
};
use gtk::{prelude::*, Orientation};
use wtype_voice::{config::Config, polish::Style, shortcuts::key_names};

pub const ENGINES: [&str; 2] = ["local", "cloud"];
pub const DELIVERIES: [&str; 3] = ["paste", "type", "copy"];
pub const STYLES: [Style; 3] = [Style::Standard, Style::Casual, Style::Lowercase];
pub const EMPTY_PAGE: &str = "Say something and it is typed here.";

fn label(text: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_max_width_chars(58);
    l.set_xalign(0.0);
    l
}
pub fn styled(text: &str, classes: &[&str]) -> gtk::Label {
    let l = label(text);
    for class in classes {
        l.add_css_class(class);
    }
    l
}
fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, spacing)
}
fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, spacing)
}
pub fn stamp(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("stamp");
    b.set_valign(gtk::Align::Center);
    b
}

/// A centred column of fixed, comfortable width that scrolls.
fn scroller(stack: &gtk::Stack, name: &str) -> gtk::Box {
    let inner = column(16);
    inner.set_halign(gtk::Align::Center);
    inner.set_size_request(640, -1);
    inner.set_margin_top(6);
    inner.set_margin_bottom(20);
    inner.set_margin_start(16);
    inner.set_margin_end(16);
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&inner)
        .build();
    stack.add_named(&scroll, Some(name));
    inner
}
/// Writing area of a sheet, clear of its red margin rule.
fn sheet_body(parent: &gtk::Box) -> gtk::Box {
    let body = column(12);
    body.set_margin_start(76);
    body.set_margin_end(40);
    body.set_margin_top(26);
    body.set_margin_bottom(36);
    parent.append(&paper::sheet(&body, true));
    body
}
fn titled_sheet(stack: &gtk::Stack, name: &str, title: &str, note: &str) -> gtk::Box {
    let body = sheet_body(&scroller(stack, name));
    // A whole page, even when there is little on it yet.
    body.set_size_request(-1, 610);
    body.set_valign(gtk::Align::Start);
    body.append(&styled(title, &["title"]));
    body.append(&styled(note, &["soft", "small"]));
    body
}

fn entry(parent: &gtk::Box, title: &str, value: &str) -> gtk::Entry {
    parent.append(&styled(title, &["small", "soft"]));
    let e = gtk::Entry::new();
    e.set_text(value);
    e.set_hexpand(true);
    e.update_property(&[gtk::accessible::Property::Label(title)]);
    parent.append(&e);
    e
}
fn secret(parent: &gtk::Box, title: &str) -> gtk::PasswordEntry {
    parent.append(&styled(title, &["small", "soft"]));
    let e = gtk::PasswordEntry::new();
    e.set_show_peek_icon(true);
    parent.append(&e);
    e
}
/// A ruled writing area.
fn editor(parent: &gtk::Box, title: &str, value: &str, height: i32) -> gtk::TextView {
    if !title.is_empty() {
        parent.append(&styled(title, &["small", "soft"]));
    }
    let text = gtk::TextView::new();
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.buffer().set_text(value);
    // Together with the type this gives the 24 px pitch of the ruled lines.
    text.set_pixels_above_lines(6);
    text.set_pixels_below_lines(3);
    text.set_left_margin(10);
    text.set_right_margin(10);
    let scroll = gtk::ScrolledWindow::builder()
        .min_content_height(height)
        .child(&text)
        .build();
    scroll.add_css_class("ruled");
    scroll.set_overflow(gtk::Overflow::Hidden);
    parent.append(&scroll);
    text
}
pub fn contents(text: &gtk::TextView) -> String {
    let b = text.buffer();
    b.text(&b.start_iter(), &b.end_iter(), false).into()
}

/// A title, an explanation and a control on the right.
fn setting(parent: &gtk::Box, title: &str, detail: &str, control: &impl IsA<gtk::Widget>) {
    let line = row(16);
    let text = column(2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&styled(title, &["heading"]));
    if !detail.is_empty() {
        let note = styled(detail, &["small", "soft"]);
        note.set_max_width_chars(46);
        text.append(&note);
    }
    line.append(&text);
    control.set_valign(gtk::Align::Center);
    line.append(control);
    parent.append(&line);
}
fn switch(parent: &gtk::Box, title: &str, detail: &str, on: bool) -> gtk::Switch {
    let s = gtk::Switch::new();
    s.set_active(on);
    s.update_property(&[gtk::accessible::Property::Label(title)]);
    setting(parent, title, detail, &s);
    s
}
fn choice(
    parent: &gtk::Box,
    title: &str,
    detail: &str,
    options: &[&str],
    selected: usize,
) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(options);
    d.set_selected(selected as u32);
    d.update_property(&[gtk::accessible::Property::Label(title)]);
    setting(parent, title, detail, &d);
    d
}
/// A shortcut's keys, a button to record new ones and, for an optional one, a
/// button to remove it. The keys are only ever written by those buttons.
fn shortcut(parent: &gtk::Box, title: &str, value: &str, optional: bool) -> gtk::Entry {
    let line = row(8);
    let name = styled(title, &["heading"]);
    name.set_hexpand(true);
    line.append(&name);
    // The entry holds the setting; the label shows it as printed on the keys.
    let keys = gtk::Entry::new();
    let shown = gtk::Label::new(None);
    shown.add_css_class("legend");
    shown.add_css_class("chosen");
    let show = {
        let shown = shown.clone();
        move |keys: &gtk::Entry| {
            let names = key_names(&keys.text());
            shown.set_text(&if names.is_empty() {
                "Not set".into()
            } else {
                names.join(" + ")
            });
        }
    };
    keys.connect_changed(show.clone());
    keys.set_text(value);
    show(&keys);
    line.append(&shown);
    line.append(&recorder(&keys));
    let clear = stamp("Clear");
    clear.connect_clicked({
        let keys = keys.clone();
        move |_| keys.set_text("")
    });
    // Kept in place when it does not apply, so the rows stay aligned.
    if !optional {
        clear.set_opacity(0.0);
        clear.set_sensitive(false);
    }
    line.append(&clear);
    parent.append(&line);
    keys
}
fn section(parent: &gtk::Box, title: &str) {
    parent.append(&styled(title, &["section"]));
}

/// One line of the getting-started note.
pub struct Step {
    line: gtk::Box,
    number: gtk::Label,
    index: &'static str,
    detail: gtk::Label,
    pub button: gtk::Button,
}
impl Step {
    fn new(parent: &gtk::Box, index: &'static str, title: &str, action: &str) -> Self {
        let line = row(14);
        let number = gtk::Label::new(Some(index));
        number.add_css_class("num");
        number.set_valign(gtk::Align::Center);
        line.append(&number);
        let text = column(1);
        text.set_hexpand(true);
        text.append(&styled(title, &["heading"]));
        let detail = styled("", &["small", "soft"]);
        detail.set_max_width_chars(48);
        text.append(&detail);
        line.append(&text);
        let button = stamp(action);
        button.add_css_class("go");
        button.set_visible(!action.is_empty());
        line.append(&button);
        parent.append(&line);
        Self {
            line,
            number,
            index,
            detail,
            button,
        }
    }
    pub fn set(&self, done: bool, detail: &str, offer: bool) {
        if done {
            self.line.add_css_class("done");
        } else {
            self.line.remove_css_class("done");
        }
        let mark = if done { "✓" } else { self.index };
        if self.number.text() != mark {
            self.number.set_text(mark);
        }
        if self.detail.text() != detail {
            self.detail.set_text(detail);
        }
        self.button.set_visible(offer);
    }
}

pub struct Ui {
    pub window: gtk::ApplicationWindow,
    pub stack: gtk::Stack,
    pub carriage: Carriage,
    pub page: Page,
    pub dateline: gtk::Label,
    pub status: gtk::Label,
    pub keys: Keycaps,
    pub ledger: gtk::Label,
    pub cancel: gtk::Button,
    pub undo: gtk::Button,
    pub copy: gtk::Button,
    pub fresh: gtk::Button,
    pub fix: gtk::Button,
    pub fix_panel: gtk::Revealer,
    pub fix_heard: gtk::Entry,
    pub fix_written: gtk::Entry,
    pub fix_save: gtk::Button,
    pub save_text: gtk::Button,
    pub open_file: gtk::Button,
    pub heard: gtk::Expander,
    pub heard_text: gtk::Label,
    pub note: gtk::Box,
    pub model_step: Step,
    pub typing_step: Step,
    pub shortcut_step: Step,
    pub try_step: Step,
    pub selected: gtk::TextView,
    pub context: gtk::TextView,

    pub notes: gtk::TextView,
    pub notes_dictate: gtk::Button,
    pub notes_copy: gtk::Button,
    pub notes_live: gtk::Label,

    pub history_search: gtk::SearchEntry,
    pub history_list: gtk::ListBox,
    pub history_empty: gtk::Label,
    pub history_opt: gtk::CheckButton,
    pub clear_history: gtk::Button,

    pub words: gtk::TextView,
    pub snippet_list: gtk::ListBox,
    pub snippet_trigger: gtk::Entry,
    pub snippet_text: gtk::Entry,
    pub snippet_add: gtk::Button,

    pub engine: gtk::DropDown,
    pub model_dir: gtk::Entry,
    pub mic: gtk::DropDown,
    pub mic_names: gtk::StringList,
    pub delivery: gtk::DropDown,
    pub style: gtk::DropDown,
    pub fillers: gtk::Switch,
    pub commands: gtk::Switch,
    pub floating_bar: gtk::Switch,
    pub free_memory: gtk::Switch,
    pub background: gtk::Switch,
    pub autostart: gtk::Switch,
    pub popup: gtk::Switch,
    pub accessibility: gtk::Switch,
    pub shortcut_button: gtk::Button,
    pub hold: gtk::Entry,
    pub toggle: gtk::Entry,
    pub paste_key: gtk::Entry,
    pub cancel_key: gtk::Entry,
    pub edit_key: gtk::Entry,
    pub shortcut_status: gtk::Label,
    pub copy_edit_command: gtk::Button,
    pub copy_paste_command: gtk::Button,
    pub use_ollama: gtk::Button,
    pub tray_status: gtk::Label,

    pub ai_polish: gtk::Switch,
    pub exact: gtk::Switch,
    pub transcription_url: gtk::Entry,
    pub transcription_model: gtk::Entry,
    pub transcription_key: gtk::PasswordEntry,
    pub cleanup_url: gtk::Entry,
    pub cleanup_model: gtk::Entry,
    pub cleanup_key: gtk::PasswordEntry,
    pub language: gtk::Entry,
    pub output_language: gtk::Entry,
    pub timeout: gtk::Entry,
    pub prompt: gtk::TextView,
    pub save: gtk::Button,
    pub delete_keys: gtk::Button,
}

/// A small paper slip with a margin rule and two typed lines.
fn mark() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_content_width(24);
    area.set_content_height(22);
    area.set_valign(gtk::Align::Center);
    area.set_draw_func(|_, cr, _, h| {
        let top = (f64::from(h) - 20.0) / 2.0;
        cr.set_source_rgb(0.945, 0.925, 0.878);
        cr.rectangle(1.0, top, 22.0, 20.0);
        let _ = cr.fill();
        cr.set_source_rgb(0.69, 0.235, 0.205);
        cr.rectangle(6.0, top, 1.0, 20.0);
        let _ = cr.fill();
        cr.set_source_rgb(0.165, 0.157, 0.145);
        for (y, long) in [(6.0, 11.0), (12.0, 7.0)] {
            cr.rectangle(9.0, top + y, long, 2.0);
            let _ = cr.fill();
        }
    });
    area
}

fn header(window: &gtk::ApplicationWindow, stack: &gtk::Stack) {
    let header = gtk::HeaderBar::new();
    let brand = row(8);
    brand.set_margin_start(8);
    brand.append(&mark());
    let word = gtk::Label::new(Some("wtype"));
    word.add_css_class("wordmark");
    brand.append(&word);
    header.pack_start(&brand);

    let tabs = row(0);
    let mut first: Option<gtk::ToggleButton> = None;
    for (name, title, key) in [
        ("home", "Page", "1"),
        ("notes", "Notes", "2"),
        ("history", "Archive", "3"),
        ("words", "Words", "4"),
        ("settings", "Settings", "5"),
    ] {
        let tab = gtk::ToggleButton::with_label(title);
        tab.add_css_class("tab");
        tab.set_tooltip_text(Some(&format!("{title} (Ctrl+{key})")));
        match &first {
            Some(group) => tab.set_group(Some(group)),
            None => {
                tab.set_active(true);
                first = Some(tab.clone());
            }
        }
        tab.connect_toggled({
            let stack = stack.clone();
            move |b| {
                if b.is_active() {
                    stack.set_visible_child_name(name);
                }
            }
        });
        stack.connect_visible_child_name_notify({
            let tab = tab.clone();
            move |s| {
                if s.visible_child_name().as_deref() == Some(name) {
                    tab.set_active(true);
                }
            }
        });
        tabs.append(&tab);
    }
    header.set_title_widget(Some(&tabs));

    let quit = stamp("Quit");
    quit.set_action_name(Some("app.quit"));
    quit.set_tooltip_text(Some("Stop Wtype and its shortcut"));
    header.pack_end(&quit);
    window.set_titlebar(Some(&header));
}

pub fn build(app: &gtk::Application, config: &Config) -> Ui {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Wtype")
        .default_width(760)
        .default_height(760)
        .build();
    window.add_css_class("wtype");
    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(220);
    header(&window, &stack);
    window.set_child(Some(&stack));

    // The page
    let home = scroller(&stack, "home");
    let note = column(10);
    note.add_css_class("note");
    note.append(&styled("To get started", &["title"]));
    let model_step = Step::new(&note, "1", "Find the speech model", "Choose folder");
    let typing_step = Step::new(&note, "2", "Let Wtype type for you", "Allow typing");
    let shortcut_step = Step::new(&note, "3", "Pick your talk key", "Set shortcut");
    let try_step = Step::new(&note, "4", "Say your first sentence", "");
    home.append(&note);

    let body = column(10);
    body.set_margin_top(22);
    body.set_margin_bottom(24);
    let head = row(10);
    head.set_margin_start(76);
    head.set_margin_end(36);
    let dateline = styled("", &["dateline"]);
    dateline.set_hexpand(true);
    dateline.set_xalign(1.0);
    head.append(&dateline);
    body.append(&head);
    let page = Page::new(EMPTY_PAGE);
    page.widget.set_margin_start(76);
    page.widget.set_margin_end(40);
    body.append(&page.widget);
    let heard = gtk::Expander::new(Some("As heard, before tidying"));
    let heard_text = styled("", &["quote", "soft"]);
    heard_text.set_selectable(true);
    heard.set_child(Some(&heard_text));
    heard.set_margin_start(76);
    heard.set_margin_end(40);
    heard.set_visible(false);
    body.append(&heard);
    let foot = row(8);
    foot.set_margin_start(76);
    foot.set_margin_end(36);
    let status = styled("", &["status"]);
    status.set_hexpand(true);
    status.set_max_width_chars(36);
    foot.append(&status);
    let cancel = stamp("Cancel · Esc");
    cancel.set_visible(false);
    let fix = stamp("Fix a word");
    fix.set_visible(false);
    let copy = stamp("Copy");
    copy.set_visible(false);
    let fresh = stamp("New page");
    fresh.set_visible(false);
    let undo = stamp("Undo cancel");
    undo.set_visible(false);
    let save_text = stamp("Save as text");
    save_text.set_visible(false);
    foot.append(&cancel);
    foot.append(&undo);
    foot.append(&save_text);
    foot.append(&fix);
    foot.append(&copy);
    foot.append(&fresh);
    body.append(&foot);
    let correction = row(8);
    correction.set_margin_start(76);
    correction.set_margin_end(36);
    let part = |placeholder: &str| {
        let e = gtk::Entry::new();
        e.set_placeholder_text(Some(placeholder));
        e.set_width_chars(12);
        e.set_hexpand(true);
        e.update_property(&[gtk::accessible::Property::Label(placeholder)]);
        e
    };
    let fix_heard = part("Wtype wrote…");
    let fix_written = part("It should be…");
    let fix_save = stamp("Remember");
    fix_save.add_css_class("go");
    correction.append(&fix_heard);
    correction.append(&fix_written);
    correction.append(&fix_save);
    let fix_panel = gtk::Revealer::new();
    fix_panel.set_transition_type(gtk::RevealerTransitionType::SlideDown);
    fix_panel.set_child(Some(&correction));
    body.append(&fix_panel);
    let carriage = Carriage::new();
    carriage.button.set_margin_start(10);
    carriage.button.set_margin_end(10);
    body.append(&carriage.button);
    home.append(&paper::sheet(&body, true));

    let keys = Keycaps::new();
    home.append(&keys.row);
    let open_file = stamp("Transcribe a recording…");
    open_file.add_css_class("desk");
    open_file.set_halign(gtk::Align::Center);
    open_file.set_tooltip_text(Some(
        "Or drop an audio or video file anywhere on this window",
    ));
    home.append(&open_file);
    let ledger = styled("", &["ledger"]);
    ledger.set_xalign(0.5);
    ledger.set_justify(gtk::Justification::Center);
    ledger.set_halign(gtk::Align::Center);
    home.append(&ledger);

    // Notes
    let notes_sheet = titled_sheet(
        &stack,
        "notes",
        "Notes",
        "A page that stays. Type, or press Dictate and talk. Saved on this computer.",
    );
    let notes = editor(&notes_sheet, "", "", 380);
    notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
    let note_actions = row(8);
    let notes_dictate = stamp("Dictate");
    notes_dictate.add_css_class("go");
    // Clicking must not take the cursor out of the note.
    notes_dictate.set_focus_on_click(false);
    let notes_copy = stamp("Copy all");
    note_actions.append(&notes_dictate);
    note_actions.append(&notes_copy);
    notes_sheet.append(&note_actions);
    let notes_live = styled("", &["soft", "small"]);
    notes_sheet.append(&notes_live);

    // Archive
    let history = titled_sheet(
        &stack,
        "history",
        "Archive",
        "What you dictated, newest first. It never leaves this computer.",
    );
    let history_opt =
        gtk::CheckButton::with_label("Keep my last 100 dictations (text only, no audio)");
    history.append(&history_opt);
    let history_search = gtk::SearchEntry::new();
    history_search.set_placeholder_text(Some("Search what you said"));
    history.append(&history_search);
    let history_empty = styled("", &["soft"]);
    history.append(&history_empty);
    let history_list = gtk::ListBox::new();
    history_list.set_selection_mode(gtk::SelectionMode::None);
    history.append(&history_list);
    let clear_history = stamp("Clear the archive");
    clear_history.set_halign(gtk::Align::Start);
    history.append(&clear_history);

    // Words
    let dictionary = titled_sheet(
        &stack,
        "words",
        "Your words",
        "Teach Wtype names it gets wrong, and phrases you say often.",
    );
    section(&dictionary, "DICTIONARY");
    dictionary.append(&styled(
        "One per line. Write “Supabase” to fix its spelling, or “super base => Supabase” to replace what was heard.",
        &["small", "soft"],
    ));
    let words = editor(&dictionary, "", &config.vocabulary.join("\n"), 168);
    section(&dictionary, "SNIPPETS");
    dictionary.append(&styled(
        "Say the trigger and the saved text is typed instead.",
        &["small", "soft"],
    ));
    let snippet_list = gtk::ListBox::new();
    snippet_list.set_selection_mode(gtk::SelectionMode::None);
    dictionary.append(&snippet_list);
    let new_snippet = row(8);
    let snippet_trigger = gtk::Entry::new();
    snippet_trigger.set_placeholder_text(Some("when I say…"));
    snippet_trigger.set_width_chars(14);
    let snippet_text = gtk::Entry::new();
    snippet_text.set_placeholder_text(Some("type this (\\n for a new line)"));
    snippet_text.set_hexpand(true);
    let snippet_add = stamp("Add");
    snippet_add.add_css_class("go");
    new_snippet.append(&snippet_trigger);
    new_snippet.append(&snippet_text);
    new_snippet.append(&snippet_add);
    dictionary.append(&new_snippet);

    // Settings
    let settings = titled_sheet(&stack, "settings", "Settings", "Saved as you change them.");
    section(&settings, "HOW IT WRITES");
    let delivery = choice(
        &settings,
        "When you finish",
        "Paste is instant and puts your clipboard back.",
        &["Paste into the app", "Type into the app", "Just copy"],
        DELIVERIES
            .iter()
            .position(|d| *d == config.delivery)
            .unwrap_or(0),
    );
    let style = choice(
        &settings,
        "Tone",
        "Casual drops the last full stop. lowercase drops capitals too.",
        &["Standard", "Casual", "lowercase"],
        STYLES.iter().position(|s| *s == config.style).unwrap_or(0),
    );
    let fillers = switch(
        &settings,
        "Leave out um, uh and stutters",
        "",
        config.remove_fillers,
    );
    let commands = switch(
        &settings,
        "Obey spoken commands",
        "“new line”, “number one… number two”, “camel case”, “scratch that”, “press enter”",
        config.spoken_commands,
    );

    section(&settings, "HOW IT LISTENS");
    let mic_names = gtk::StringList::new(&["System default"]);
    let mic = gtk::DropDown::new(Some(mic_names.clone()), gtk::Expression::NONE);
    if !config.microphone.is_empty() {
        mic_names.append(&config.microphone);
        mic.set_selected(1);
    }
    mic.set_size_request(220, -1);
    setting(&settings, "Microphone", "", &mic);
    let shortcut_button = stamp("Set shortcut");
    setting(
        &settings,
        "Talk key",
        "Hold to talk, or tap once for hands-free, which ends after 30 seconds of quiet.",
        &shortcut_button,
    );
    let shortcut_status = styled("Global shortcuts are off.", &["small", "soft"]);
    settings.append(&shortcut_status);

    section(&settings, "SHORTCUTS");
    settings.append(&styled(
        "Press Record, then the keys you want. Use Ctrl, Alt, Shift or Super with a key, or an F key.",
        &["small", "soft"],
    ));
    let hold = shortcut(&settings, "Hold to talk", &config.hold_shortcut, false);
    let toggle = shortcut(
        &settings,
        "Start or stop hands-free",
        &config.toggle_shortcut,
        false,
    );
    let paste_key = shortcut(
        &settings,
        "Paste last dictation",
        &config.paste_shortcut,
        true,
    );
    let cancel_key = shortcut(&settings, "Cancel dictation", &config.cancel_shortcut, true);
    let edit_key = shortcut(
        &settings,
        "Edit highlighted text",
        &config.edit_shortcut,
        true,
    );
    // Voice editing is only on Linux.
    if !cfg!(target_os = "linux") {
        if let Some(line) = settings.last_child() {
            line.set_visible(false);
        }
    }
    if cfg!(target_os = "linux") {
        settings.append(&styled(
            "Your desktop asks you to approve new keys, and may keep an earlier choice; change that in its keyboard settings.",
            &["small", "soft"],
        ));
    }

    // These rely on desktop features only Linux has so far.
    let extra = column(12);
    extra.set_visible(cfg!(target_os = "linux"));
    settings.append(&extra);
    section(&extra, "MORE KEYS");
    extra.append(&styled(
        "Add these in your desktop’s Settings › Keyboard › Custom Shortcuts, with any keys you like.",
        &["small", "soft"],
    ));
    let copy_edit_command = stamp("Copy command");
    setting(
        &extra,
        "Edit highlighted text by voice",
        "Highlight text, press the key, say the change, press it again.",
        &copy_edit_command,
    );
    let copy_paste_command = stamp("Copy command");
    setting(
        &extra,
        "Paste last dictation",
        "For when the words went to the wrong place.",
        &copy_paste_command,
    );
    let use_ollama = stamp("Use Ollama");
    setting(
        &extra,
        "Model for voice editing",
        "Editing needs a text model. Ollama runs one on this computer; or set your own provider under Advanced.",
        &use_ollama,
    );

    section(&settings, "ON YOUR DESKTOP");
    let floating_bar = switch(
        &settings,
        "Floating slip",
        "Shows your words above whatever you are working in.",
        config.floating_bar,
    );
    let background = switch(
        &settings,
        "Keep listening for the key after closing",
        "",
        config.run_in_background,
    );
    let autostart = switch(&settings, "Start when I log in", "", false);
    let free_memory = switch(
        &settings,
        "Free memory when idle",
        "After 10 quiet minutes, frees about 1 GB. It wakes while you start talking.",
        config.free_memory_when_idle,
    );
    let tray_status = styled("", &["small", "soft"]);
    settings.append(&tray_status);
    if !cfg!(target_os = "linux") {
        for control in [&floating_bar, &background, &autostart] {
            if let Some(line) = control.parent() {
                line.set_visible(false);
            }
        }
        tray_status.set_visible(false);
    }

    let advanced = gtk::Expander::new(Some("Advanced"));
    advanced.set_margin_top(14);
    let more = column(10);
    section(&more, "SPEECH ENGINE");
    let engine = choice(
        &more,
        "Recognise speech",
        "On this computer is private, free and works offline.",
        &["On this computer", "Cloud provider"],
        ENGINES
            .iter()
            .position(|e| *e == config.engine)
            .unwrap_or(0),
    );
    let model_dir = entry(
        &more,
        "Model folder (blank uses the default)",
        &config.model_dir,
    );
    let popup = switch(
        &more,
        "Notification banners",
        "Used when the floating slip is off.",
        config.recording_popup,
    );
    let accessibility = switch(
        &more,
        "Accessibility insertion",
        "A fallback when typing is not allowed. Reads the focused field locally.",
        config.automatic_insertion,
    );
    if let Some(line) = accessibility.parent() {
        line.set_visible(cfg!(target_os = "linux"));
    }
    section(&more, "CLOUD AND AI POLISH");
    let ai_polish = switch(
        &more,
        "AI polish",
        "Sends the transcript to your provider to be rewritten.",
        config.ai_polish,
    );
    let exact = switch(
        &more,
        "Preserve exact wording",
        "Cloud engine only: skip rewriting.",
        config.exact_wording,
    );
    let transcription_url = entry(&more, "Transcription base URL", &config.transcription_url);
    let transcription_model = entry(&more, "Transcription model ID", &config.transcription_model);
    let transcription_key = secret(
        &more,
        "New transcription API key · blank keeps the saved key",
    );
    let cleanup_url = entry(&more, "Cleanup base URL", &config.cleanup_url);
    let cleanup_model = entry(&more, "Cleanup model ID", &config.cleanup_model);
    let cleanup_key = secret(&more, "New cleanup API key · shared when both URLs match");
    let language = entry(
        &more,
        "Spoken language code (cloud) · blank detects it",
        &config.language,
    );
    let output_language = entry(
        &more,
        "Translate into · blank keeps the spoken language",
        &config.output_language,
    );
    let timeout = entry(
        &more,
        "Request timeout in seconds",
        &config.timeout_seconds.to_string(),
    );
    let prompt = editor(&more, "Cleanup preferences", &config.custom_prompt, 72);
    let selected = editor(
        &more,
        "Edit by voice: paste text here, then dictate the change",
        "",
        72,
    );
    let context = editor(&more, "Spelling context for AI polish", "", 48);
    let buttons = row(8);
    let save = stamp("Save providers and keys");
    save.add_css_class("go");
    let delete_keys = stamp("Delete keys");
    buttons.append(&save);
    buttons.append(&delete_keys);
    more.append(&buttons);
    more.append(&styled(
        "Keys are kept in the desktop keyring, never in plain text.",
        &["small", "soft"],
    ));
    advanced.set_child(Some(&more));
    settings.append(&advanced);
    let colophon = styled(
        "No account, no telemetry, no word limit. Speech model: NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0). Built on Notype, MIT license.",
        &["small", "soft"],
    );
    colophon.set_margin_top(18);
    settings.append(&colophon);

    Ui {
        window,
        stack,
        carriage,
        page,
        dateline,
        status,
        keys,
        ledger,
        cancel,
        undo,
        copy,
        fresh,
        fix,
        fix_panel,
        fix_heard,
        fix_written,
        fix_save,
        save_text,
        open_file,
        heard,
        heard_text,
        note,
        model_step,
        typing_step,
        shortcut_step,
        try_step,
        selected,
        context,
        notes,
        notes_dictate,
        notes_copy,
        notes_live,
        history_search,
        history_list,
        history_empty,
        history_opt,
        clear_history,
        words,
        snippet_list,
        snippet_trigger,
        snippet_text,
        snippet_add,
        engine,
        model_dir,
        mic,
        mic_names,
        delivery,
        style,
        fillers,
        commands,
        floating_bar,
        free_memory,
        background,
        autostart,
        popup,
        accessibility,
        shortcut_button,
        hold,
        toggle,
        paste_key,
        cancel_key,
        edit_key,
        shortcut_status,
        copy_edit_command,
        copy_paste_command,
        use_ollama,
        tray_status,
        ai_polish,
        exact,
        transcription_url,
        transcription_model,
        transcription_key,
        cleanup_url,
        cleanup_model,
        cleanup_key,
        language,
        output_language,
        timeout,
        prompt,
        save,
        delete_keys,
    }
}
