<div align="center">

<img src="linux/resources/app.wtype.linux.svg" width="128" alt="Wtype logo: a voice waveform in the shape of a W">

# Wtype

**Offline voice typing for Linux, Windows and macOS.**<br>
Hold a key, talk, let go, and your words are typed where the cursor is.

[![License: MIT](https://img.shields.io/badge/license-MIT-034f46)](LICENSE)
[![Platforms: Linux, Windows, macOS](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-2a2825)](#install)
[![Rust 1.89+](https://img.shields.io/badge/rust-1.89%2B-8d4038)](https://rustup.rs)
[![Speech: on device](https://img.shields.io/badge/speech-on%20device-6b4429)](#privacy)
[![Status: early](https://img.shields.io/badge/status-early-f0ae39)](#project-status)

[See it](#see-it-in-action) · [Install](#install) · [Quick start](#quick-start) · [Usage](#usage) · [Troubleshooting](#troubleshooting) · [Contributing](#contributing)

<img src="docs/images/wtype-slip.png" width="600" alt="The floating slip while listening, and stamped once the text is typed">

</div>

## See it in action

<p align="center">
  <img src="docs/images/wtype-demo.gif" width="560" alt="Animated mock-ups of Wtype: speaking a question to Claude, dictating an email that is tidied up, naming a variable in a code editor, and rewriting a highlighted chat message by voice">
</p>

<p align="center"><sub>Animated mock-ups with sample text, not screen recordings. The clean-up shown is Wtype's own; voice editing needs a text model such as Ollama. Wtype is not affiliated with the apps shown.</sub></p>

## Why Wtype

* **Private by default.** Speech is recognised on your computer. No account, no telemetry.
* **No word limit.** Dictate up to ten minutes at a time, as often as you like.
* **Works where you type.** Text is pasted or typed into the focused app.
* **Kind to your microphone.** It is open only while you record, and hands-free
  stops by itself after 30 seconds of quiet.

## Contents

- [See it in action](#see-it-in-action)
- [Features](#features)
- [Install](#install)
- [Quick start](#quick-start)
- [Usage](#usage)
- [Performance](#performance)
- [Privacy](#privacy)
- [Troubleshooting](#troubleshooting)
- [How it works](#how-it-works)
- [Project status](#project-status)
- [Contributing](#contributing)
- [Credits and license](#credits-and-license)

## Features

| | |
| --- | --- |
| **Live dictation** | Words appear as you speak, on a floating paper slip on Linux |
| **25 European languages** | NVIDIA Parakeet TDT 0.6B v3 |
| **Clean text** | Removes "um", "uh" and stutters; "at 2, actually 3" becomes "at 3" |
| **Your words** | Dictionary, spoken snippets, three writing styles, and **Fix a word** |
| **Voice editing** | Linux: change highlighted text with a local Ollama model or your own provider |
| **Your shortcuts** | Record your own keys for talking, hands-free, paste last and cancel |
| **Recordings** | Drop an audio or video file on the window to transcribe it (needs `ffmpeg`) |
| **Notes and archive** | A Notes page and a searchable local archive (off until you turn it on) |
| **Safety nets** | Undo an accidental cancel, paste the last dictation again, muted-mic warning |

## Install

| System | Command runs in | How |
| --- | --- | --- |
| **Linux** | A terminal | [Install on Linux](#linux) |
| **Windows** 10 or 11 | PowerShell | [Install on Windows](#windows) |
| **macOS** | Terminal, with [Homebrew](https://brew.sh) | [Install on macOS](#macos) |

Each command installs the tools it needs, downloads the speech model (about
670 MB, once) and builds Wtype on your computer. The model download is pinned to
a fixed version and checked against SHA-256 checksums. Run it again to update.

### Linux

```bash
curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.sh | sh
```

It works with `apt`, `dnf` and `pacman`. It installs the system packages (it asks
for your password), installs Rust with rustup if yours is missing or older than
1.89, then builds Wtype for your user. [Read the script](get.sh) first if you like.

Open **Wtype** from your app launcher and follow the getting-started note.

To remove it:

```bash
~/.local/src/Wtype/linux/install.sh --uninstall
```

<details>
<summary><b>Install by hand instead</b></summary>

Developed on Ubuntu 26.04 with GNOME on Wayland. You need
[Rust](https://rustup.rs) 1.89 or newer and a few packages.

Ubuntu 26.04:

```bash
sudo apt install git curl build-essential pkg-config libgtk-4-dev libasound2-dev libdbus-1-dev libonnxruntime1.23 xclip ffmpeg
```

Debian 13 and Ubuntu 25.04 or 25.10: the same, with `libonnxruntime1.21`.

Fedora 41 or newer:

```bash
sudo dnf install git curl gcc pkgconf-pkg-config gtk4-devel alsa-lib-devel dbus-devel onnxruntime xclip ffmpeg-free
```

Arch:

```bash
sudo pacman -S --needed git curl base-devel gtk4 alsa-lib dbus onnxruntime-cpu xclip ffmpeg
```

Ubuntu 24.04 and others without a package: download an
[ONNX Runtime release](https://github.com/microsoft/onnxruntime/releases) (1.17
or newer) and copy its `lib/libonnxruntime.so.*` file into
`~/.local/share/wtype-voice/runtime/`.

On Cinnamon, XFCE, MATE, i3 and other X11 desktops add `xdotool`; on Sway or
Hyprland add the `wtype` typing tool. They let Wtype type into other apps there.

Download the speech model (about 670 MB, once):

```bash
for f in encoder-model.int8.onnx decoder_joint-model.int8.onnx vocab.txt; do
  curl -L --create-dirs -o "$HOME/parakeet/$f" "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/58ad42ca7cd6be27495249391ac7ad53db30d16e/$f"
done
```

Then get the code and install it:

```bash
git clone https://github.com/MrinallSamal-byte/Wtype.git
```

```bash
cd Wtype/linux && ./install.sh "$HOME/parakeet"
```

</details>

### Windows

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.ps1 | iex
```

It installs [MSYS2](https://www.msys2.org) with `winget` if you do not have it,
adds GTK and a compiler there, then builds Wtype and adds it to the Start menu.
Expect a few gigabytes of disk space and a long first run.
[Read the script](get.ps1) first if you like.

### macOS

In Terminal, with [Homebrew](https://brew.sh) installed:

```bash
curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get-mac.sh | sh
```

It installs GTK and ONNX Runtime with Homebrew, builds Wtype and puts
**Wtype.app** in the Applications folder inside your home folder. macOS asks for
microphone and Accessibility access; after an update you may have to grant them
again. [Read the script](get-mac.sh) first if you like.

### What differs on Windows and macOS

Dictation, clean-up, spoken commands, notes and the archive work the same. The
floating slip, tray icon, voice editing and accessibility insertion are Linux
only for now, and closing the window quits Wtype.

## Quick start

1. Open **Wtype**.
2. Allow typing when your system asks.
3. Click **Set shortcut** and approve any dialog.
4. Click into any text box, hold the talk key, speak, and let go.

## Usage

### Keys

| Action | Linux | Windows | macOS |
| --- | --- | --- | --- |
| Hold to talk (a tap goes hands-free) | Ctrl+Space | Ctrl+Space | Option+Space |
| Start or finish hands-free | Super+Z | Ctrl+F8 | Option+Z |
| Cancel, with the Wtype window focused | Esc | Esc | Esc |

Turn the shortcuts on with **Set shortcut** in Settings. To change them, open
**Settings → Shortcuts**, press **Record** and then the keys you want; you can
also give paste last dictation and cancel their own keys. While shortcuts are on,
other apps do not receive them.

On Linux you can also add custom shortcuts in your desktop's keyboard settings
(Settings in the app copies each command for you):

| Command | Does |
| --- | --- |
| `wtype-voice --toggle` | Start or finish dictation |
| `wtype-voice --paste-last` | Paste the last dictation again |
| `wtype-voice --edit-selection` | Change the highlighted text by voice |

### Spoken commands

| Say | Result |
| --- | --- |
| "new line", "new paragraph" | Line or paragraph break |
| "bullet point" | A bulleted line |
| "number one … number two" | A numbered list |
| "question mark" | ? |
| "scratch that" | Removes what you just said |
| "press enter" | Presses Enter after typing |
| "camel case", "snake case", "kebab case", "all caps" | Shapes the words that follow, up to the next pause |

## Performance

Ryzen 5 4600H, CPU only, synthetic English speech fed at speaking pace. Time from
the end of speech to the finished text:

| Speech | Wait |
| --- | --- |
| 3 s | 0.25 s |
| 8 s | 0.45 s |
| 15 s | 0.4–0.55 s |
| 40 s | 0.7 s |

Typing it into another app adds about 0.1–0.2 s.

## Privacy

Audio and text stay on your computer. Nothing is sent anywhere unless you set up
a remote provider yourself. Installing downloads packages, the code and the
speech model. The archive is off until you turn it on. Details:
[docs/linux/PRIVACY.md](docs/linux/PRIVACY.md).

## Troubleshooting

<details>
<summary><b>The shortcut does nothing, or uses different keys</b></summary>

Your desktop may keep an earlier choice; change it in its keyboard settings. If it
has no global shortcuts, add a custom shortcut that runs `wtype-voice --toggle`
while Wtype is running.
</details>

<details>
<summary><b>"I can't hear you"</b></summary>

Check that the microphone is not muted, or pick another one in **Settings**.
</details>

<details>
<summary><b>ONNX Runtime is missing</b></summary>

Install your distribution's `libonnxruntime` (1.17 or newer), or copy the library
into `~/.local/share/wtype-voice/runtime/`.
</details>

<details>
<summary><b>Text does not appear in other apps</b></summary>

Allow typing in Wtype. On Linux install `xclip`; X11 desktops also need
`xdotool`, and Sway and Hyprland need `wtype`. On macOS, turn Wtype on under
System Settings, Privacy & Security, Accessibility. Or choose **Just copy** in
Settings.
</details>

## How it works

Wtype is written in Rust with GTK4. Audio is captured only during a recording,
split at pauses, and recognised by the Parakeet model through ONNX Runtime while
you are still speaking. The text is tidied, then pasted or typed for you. See
[docs/linux/ARCHITECTURE.md](docs/linux/ARCHITECTURE.md).

## Project status

Early. On each change, GitHub's machines run the three installers on a clean
Linux, Windows and macOS system, without the speech model, and check that the
app builds; the tests run on all three. **Dictating, global shortcuts and typing
into other apps have not been tried by a person on Windows or macOS**, and still
need testing on real Linux desktops. ARM is untested. Recognition speed was
measured on one Ubuntu 26.04 machine.

## Contributing

Bug reports and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md),
then run the checks:

```bash
cd linux && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings && cargo test --locked
```

[Report a bug or request a feature](https://github.com/MrinallSamal-byte/Wtype/issues).

## Credits and license

Wtype is based on [Notype](https://github.com/nishant-Tiwari24/notype) by
Nishant Tiwari and its contributors, which began as a fork of
[FreeFlow](https://github.com/zachlatta/freeflow) by Zach Latta.

The on-device engine, live floating slip, typewriter design and the features
above that build on them were added by Mrinall Samal.

Created by **Mrinall Samal**. [MIT license](LICENSE). See [ThirdPartyNotices.md](ThirdPartyNotices.md). Speech
model: NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0). Typefaces: Special Elite
(Apache 2.0), EB Garamond and Figtree (OFL).
