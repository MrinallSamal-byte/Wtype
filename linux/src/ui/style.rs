//! A writing desk: cream paper, typewriter ink, green for actions. The paper
//! stays cream in the dark; only the desk around it changes.

use gtk::gdk;

struct Desk {
    wood: &'static str,
    text: &'static str,
    faint: &'static str,
}
const DAY: Desk = Desk {
    wood: "#c9bfac",
    text: "#2a2825",
    faint: "#4f483d",
};
const NIGHT: Desk = Desk {
    wood: "#1d1813",
    text: "#eee6d4",
    faint: "#a89d88",
};

pub fn prefers_dark() -> bool {
    let schema = "org.gnome.desktop.interface";
    gtk::gio::SettingsSchemaSource::default()
        .and_then(|source| source.lookup(schema, true))
        .filter(|s| s.has_key("color-scheme"))
        .is_some_and(|_| {
            use gtk::gio::prelude::SettingsExt;
            gtk::gio::Settings::new(schema).string("color-scheme") == "prefer-dark"
        })
}

pub fn install() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    let d = if prefers_dark() { NIGHT } else { DAY };
    let css = SHEET
        .replace("@wood", d.wood)
        .replace("@text", d.text)
        .replace("@faint", d.faint);
    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// Ink #2a2825, soft ink #6b6458, green #034f46, cream #ffffeb. The `@wood`,
/// `@text` and `@faint` names follow the desktop's light or dark setting.
const SHEET: &str = r#"
window.typeslip { background: @wood; color: @text; font-family: Figtree, Ubuntu, sans-serif; font-size: 14px; }
window.typeslip headerbar { background: @wood; color: @text; box-shadow: none; border: none; min-height: 52px; }
window.typeslip headerbar windowcontrols button { background: transparent; border: none; box-shadow: none; padding: 0; min-width: 26px; min-height: 26px; color: @text; }
.wordmark { font-family: "EB Garamond", Georgia, serif; font-size: 26px; font-weight: 600; }

/* Index tabs */
window.typeslip button.tab { background: transparent; border: none; box-shadow: none; border-radius: 0; padding: 5px 2px 3px 2px; margin: 0 10px; min-height: 0; min-width: 0; color: @faint; font-family: "Special Elite", "Courier New", monospace; font-size: 15px; border-bottom: 2px solid transparent; transition: color 160ms ease, border-color 220ms ease; }
window.typeslip button.tab:hover { color: @text; }
window.typeslip button.tab:checked { color: @text; border-bottom-color: #b9483f; }
window.typeslip headerbar button.stamp { color: @text; border-color: alpha(@text, 0.45); }
/* Buttons that sit on the desk rather than on paper. */
window.typeslip button.stamp.desk { color: @text; border-color: alpha(@text, 0.45); }
window.typeslip button.stamp.desk:hover { background: alpha(@text, 0.1); }

/* Anything on paper is written in ink. */
.sheet, .sheet label { color: #2a2825; }
.sheet .soft { color: #6b6458; }
.small { font-size: 12.5px; }
.title { font-family: "Special Elite", "Courier New", monospace; font-size: 26px; }
.heading { font-family: "Special Elite", "Courier New", monospace; font-size: 16px; }
.sheet label.section { font-family: "Special Elite", "Courier New", monospace; font-size: 13px; color: #8d4038; border-bottom: 1px dashed rgba(42,40,37,0.32); padding-bottom: 4px; margin-top: 14px; }
.sheet label.typed { font-family: "Special Elite", "Courier New", monospace; font-size: 21px; line-height: 1.5; }
.sheet label.typed.hint { color: rgba(42,40,37,0.45); }
.sheet label.typed.draft { color: rgba(42,40,37,0.64); }
.sheet label.status { font-family: "Special Elite", "Courier New", monospace; font-size: 13px; color: #6b6458; }
.sheet label.dateline { font-family: "Special Elite", "Courier New", monospace; font-size: 13px; color: #6b6458; }
.legend { font-family: "Special Elite", "Courier New", monospace; font-size: 14px; color: @text; }
.ledger { font-family: "Special Elite", "Courier New", monospace; font-size: 13px; color: @faint; }

/* Keycaps */
.key { font-family: "EB Garamond", Georgia, serif; font-weight: 600; font-size: 17px; color: #2a2825; background: linear-gradient(to bottom, #fbf8f0, #e6e0d2); border-radius: 9px; padding: 4px 13px; min-width: 22px; box-shadow: 0 4px 0 #7b7467, 0 6px 9px rgba(30,20,10,0.28); margin-top: 2px; margin-bottom: 6px; transition: box-shadow 90ms ease, margin 90ms ease; }
.key.down { box-shadow: 0 1px 0 #7b7467, 0 2px 4px rgba(30,20,10,0.28); margin-top: 5px; margin-bottom: 3px; background: linear-gradient(to bottom, #f1ece0, #dcd5c4); }

window.typeslip button.rail { background: transparent; border: none; box-shadow: none; padding: 0; border-radius: 0; }
window.typeslip button.rail:focus-visible { outline: 2px dashed #034f46; outline-offset: -6px; }

/* Rubber-stamp buttons */
window.typeslip button.stamp { background: transparent; color: #2a2825; border: 1.5px solid rgba(42,40,37,0.5); border-radius: 6px; box-shadow: none; padding: 4px 12px; min-height: 0; font-family: "Special Elite", "Courier New", monospace; font-size: 13px; transition: background 140ms ease, transform 100ms ease; }
window.typeslip button.stamp:hover { background: rgba(42,40,37,0.09); }
window.typeslip button.stamp:active { transform: translateY(2px); }
window.typeslip button.stamp label { color: inherit; }
window.typeslip button.stamp.go { background: #034f46; border-color: #034f46; color: #ffffeb; }
window.typeslip button.stamp.go:hover { background: #05675b; }
window.typeslip button.stamp:disabled { opacity: 0.35; }

/* The getting-started note */
.note { background: #fbf4d8; border-radius: 3px; padding: 14px 18px 16px 18px; box-shadow: 0 1px 2px rgba(40,30,10,0.25), 0 7px 16px rgba(40,30,10,0.16); border-top: 6px solid rgba(240,174,57,0.8); }
.note, .note label { color: #2a2825; }
.note .soft { color: #6b6458; }
.note label.num { font-family: "Special Elite", "Courier New", monospace; font-size: 15px; border: 1.5px solid #2a2825; border-radius: 99px; min-width: 25px; min-height: 25px; }
.note .done label.num { background: #034f46; border-color: #034f46; color: #ffffeb; }
.note .done label.heading { color: #6b6458; text-decoration: line-through; }

/* Fields are lines on the page, not boxes. */
window.typeslip entry, window.typeslip passwordentry { background: rgba(255,253,245,0.5); color: #2a2825; border: none; border-bottom: 1.5px solid rgba(42,40,37,0.45); border-radius: 3px 3px 0 0; min-height: 32px; box-shadow: none; outline: none; }
window.typeslip entry:focus-within, window.typeslip passwordentry:focus-within { border-bottom-color: #034f46; background: #fffdf5; }
window.typeslip entry image, window.typeslip entry placeholder { color: #6b6458; }
window.typeslip textview, window.typeslip textview text { background: transparent; color: #2a2825; caret-color: #2a2825; font-family: "Special Elite", "Courier New", monospace; font-size: 15px; }
.ruled { background-color: rgba(255,253,245,0.45); background-image: repeating-linear-gradient(to bottom, transparent 0px, transparent 23px, rgba(70,110,160,0.25) 23px, rgba(70,110,160,0.25) 24px); border-radius: 3px; border: 1px solid rgba(42,40,37,0.18); }

window.typeslip list, window.typeslip list > row { background: transparent; color: #2a2825; }
window.typeslip list > row { border-bottom: 1px dashed rgba(42,40,37,0.28); padding: 11px 2px; }
.sheet label.postmark { font-family: "Special Elite", "Courier New", monospace; font-size: 11.5px; color: #9c3d35; }
.sheet label.quote { font-family: "Special Elite", "Courier New", monospace; font-size: 15px; }

window.typeslip dropdown > button { background: rgba(255,253,245,0.6); color: #2a2825; border: 1px solid rgba(42,40,37,0.35); border-radius: 6px; box-shadow: none; min-height: 26px; padding: 2px 10px; }
window.typeslip popover > contents { background: #f6f2e7; color: #2a2825; }
window.typeslip popover label { color: #2a2825; }
window.typeslip popover listview > row:hover, window.typeslip popover listview > row:selected { background: rgba(3,79,70,0.14); }

window.typeslip switch { background: rgba(42,40,37,0.25); border: none; box-shadow: none; }
window.typeslip switch:checked { background: #034f46; }
window.typeslip switch slider { background: #ffffeb; box-shadow: 0 1px 3px rgba(0,0,0,0.35); }
window.typeslip checkbutton check { background: #fffdf5; border: 1.5px solid #6b6458; box-shadow: none; color: #ffffeb; }
window.typeslip checkbutton check:checked { background: #034f46; border-color: #034f46; }
window.typeslip expander-widget > box > title, window.typeslip expander-widget > box > title label { color: #6b6458; font-family: "Special Elite", "Courier New", monospace; }
"#;
