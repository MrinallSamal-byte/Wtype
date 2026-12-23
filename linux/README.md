# Wtype for Linux — development

Native Rust + GTK4 application. This is an
working development implementation, **not a production release candidate**. Background
operation, native recording banners, a StatusNotifier indicator and opt-in AT-SPI
insertion are implemented. Cross-desktop and Brave compatibility testing is pending.

Build dependencies (Ubuntu/Debian, run yourself if needed):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libasound2-dev libdbus-1-dev
```

Install a current stable Rust toolchain. Then, from `linux/`:

```sh
cargo build --locked
cargo run --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
WTYPE_PORTAL_TEST=1 dbus-run-session --config-file=tests/session-bus.conf -- \
  cargo test --locked --test typer -- --ignored
```

Core tests without native development libraries:

```sh
cargo test --locked --no-default-features
```

## Install

```sh
./install.sh /path/to/parakeet-tdt-0.6b-v3-int8
```

This builds, then installs for your user only (binary, launcher and icon). The
model folder needs `encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx` and
`vocab.txt`. Also required: your distribution's `libonnxruntime`, and `xclip` for
instant paste. `./install.sh --uninstall` removes it.

## First run

1. Open Wtype from the launcher.
2. **Allow typing** and approve the desktop dialog, so text appears at your cursor.
3. **Set shortcut** and approve the desktop dialog. Wtype asks for **Ctrl+Space**
   (talk) and **Super+Z** (hands-free). While they are on, other apps no longer
   receive those two combinations.
4. Click into any text field, hold **Ctrl+Space**, speak, let go.

Tap the shortcut instead of holding it to go hands-free; tap again to finish. A
hands-free recording also ends by itself after 30 seconds of quiet, so the
microphone is not left open; the last ten seconds are counted down. If
your desktop's shortcuts do not work, bind any key to `wtype-voice --toggle`.

## The window

A sheet of paper in wtype-voice's typewriter style. Your words are typed onto it, the
walnut carriage on the rail is the **Speak** button, and your talk key is drawn as
keycaps. A short getting-started note stays until setup is done. Tabs: Page,
Notes, Archive, Words, Settings (Ctrl+1 to Ctrl+5). **Esc** cancels a recording.
The floating bar is a paper slip that is rubber-stamped when your text lands.

## What it does

* On-device recognition (Parakeet TDT 0.6B v3, 25 languages): offline, no account,
  no word limit, up to ten minutes per dictation.
* Phrases are decoded at each pause and shown live in a floating slip.
* Removes um/uh and stutters; "scratch that", "new line", "new paragraph",
  "bullet point", "question mark", "press enter"; "at 2, actually 3" becomes "at 3".
* Dictionary (`super base => Supabase`), spoken snippets, three writing styles.
* Paste or type into the focused app, local history with search, usage totals.
* **Fix a word:** highlight a wrong word, give the right spelling, and it is
  remembered in your dictionary.
* **Transcribe a recording:** choose or drop an audio or video file (up to one
  hour; needs `ffmpeg`), then copy the text or save it.
* Warns within a few seconds when the microphone is muted or silent, and one
  minute before a recording reaches its limit.
* **Undo cancel** brings back a recording cancelled by mistake, for one minute.
* "number one … number two" makes a numbered list; "camel case", "snake case",
  "kebab case" and "all caps" shape the words that follow, up to the next pause.
* **Notes:** a page that stays, for typing or dictating into.

## Extra keys

Add these as custom shortcuts in your desktop's keyboard settings (Settings has a
button that copies each command):

| Command | Does |
| --- | --- |
| `wtype-voice --toggle` | Start or finish dictation |
| `wtype-voice --paste-last` | Paste the last dictation again |
| `wtype-voice --edit-selection` | Change the highlighted text by voice |

**Voice editing** needs a text model. Press **Use Ollama** in Settings to use one
on this computer (start Ollama first), or set your own provider under Advanced.
On a Ryzen 5 4600H with `qwen2.5-coder:3b`, a first edit took about 7 s and later
short ones about 1–2 s. The result replaces the highlight; Ctrl+Z undoes it.
* Cloud transcription, AI polish and Edit Mode remain available as options.

## Measured speed

Ryzen 5 4600H, CPU only, synthetic English speech fed at speaking pace. Time from
the end of the recording to the finished text:

| Speech | Wait | Decoding everything at the end |
| --- | --- | --- |
| 3 s | 0.25 s | 0.2 s |
| 8 s | 0.45 s | 0.5 s |
| 15 s | 0.4–0.55 s | 1.0 s |
| 40 s | 0.7 s | 3.0 s |

Delivery adds about 0.1–0.2 s. The loaded model uses about 1 GB of memory. After
ten idle minutes it is released (Settings, **Free memory when idle**) and loads
again, in about 2.2 s, while you start your next dictation.
Reproduce with `cargo run --release --example bench -- MODEL_DIR file.wav`.

## Not yet verified or missing

Physical shortcut delivery, typing permission and pasting on a real GNOME session
need a manual check; automated tests use a synthetic portal. Accuracy was checked
on synthetic speech only. Reading highlighted text from a real desktop
session has not been tried. There is no per-application style, because GNOME does
not tell applications which window has focus, and no syncing between devices. On GNOME the tray icon needs an
indicator extension.

[Architecture](../docs/linux/ARCHITECTURE.md) ·
[Build/test details](../docs/linux/DEVELOPMENT.md) ·
[Installation](../docs/linux/INSTALLATION.md) ·
[Privacy](../docs/linux/PRIVACY.md)

The window test that `tests/run_ui.py` drove was tied to the previous layout and
has been removed; it needs rewriting.

`python3 tests/run_desktop.py` checks insertion/tray protocols.
`python3 tests/run_ui.py --backend wayland --native-insertion` checks a separate GTK
target on private nested Weston (requires Xvfb, xdotool and at-spi2-core for tests only).
