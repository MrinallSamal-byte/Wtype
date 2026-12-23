<p align="center">
  <img src="linux/resources/app.wtype.linux.svg" width="128" alt="Wtype logo: a voice waveform in the shape of a W">
</p>

# Wtype

**Offline voice typing for Linux.** Hold a key, talk, let go, and your words are
typed where the cursor is. Speech is recognised on your own computer: no account,
no word limit, no telemetry.

by **Mrinall Samal**

[Install](#install) · [Keys](#keys) · [Privacy](#privacy)

![The floating slip while listening, and stamped once the text is typed](docs/images/wtype-slip.png)

## Features

**Dictation**

* Live words on a floating paper slip while you speak.
* Hold **Ctrl+Space** to talk, or tap once for hands-free, which ends after 30
  seconds of quiet.
* 25 European languages (NVIDIA Parakeet TDT 0.6B v3), up to ten minutes at a time.
* Removes "um", "uh" and stutters; "at 2, actually 3" becomes "at 3".
* Spoken commands: "new line", "bullet point", "number one … number two",
  "question mark", "scratch that", "press enter", "camel case", "snake case".

**Your words**

* Dictionary, spoken snippets and three writing styles.
* **Fix a word** once and it is remembered.

**Beyond dictation**

* **Edit highlighted text by voice** with a local Ollama model or your own provider.
* **Transcribe recordings:** drop an audio or video file on the window.
* **Notes** page, searchable local archive, paste the last dictation again.
* **Undo cancel** for an accidental Esc.
* Warns when the microphone is silent, and frees about 1 GB of memory when idle.

## Speed

Ryzen 5 4600H, CPU only, synthetic English speech fed at speaking pace. Time from
the end of speech to the finished text:

| Speech | Wait |
| --- | --- |
| 3 s | 0.25 s |
| 8 s | 0.45 s |
| 15 s | 0.4–0.55 s |
| 40 s | 0.7 s |

Typing it into another app adds about 0.1–0.2 s.

## Install

| System | Wtype | How |
| --- | --- | --- |
| **Linux** | Yes | One command, below |
| **Windows** | Not yet | [See below](#windows-and-macos) |
| **macOS** | Not yet | [See below](#windows-and-macos) |

### Linux

```bash
curl -fsSL https://raw.githubusercontent.com/MrinallSamal-byte/Wtype/main/get.sh | sh
```

It works with `apt`, `dnf` and `pacman`. It installs the system packages (it asks
for your password), installs Rust with rustup if yours is missing or older than
1.89, downloads the speech model (about 670 MB, once), then builds Wtype for your
user. Run it again to update. [Read the script](get.sh) first if you like.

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
  curl -L --create-dirs -o "$HOME/parakeet/$f" "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/main/$f"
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

### Windows and macOS

Wtype is built for the Linux desktop and has **no Windows or macOS version**, so
there is no command that installs it there. These related projects are
**different apps**, made and maintained by other people, with their own features
and privacy terms:

* **Windows:** the
  [Notype preview](https://github.com/nishant-Tiwari24/notype/releases) by Nishant
  Tiwari and contributors. It is unsigned, so Windows may warn before running it.
* **macOS:** [FreeFlow](https://github.com/zachlatta/freeflow) by Zach Latta. By
  default it sends your speech to an online provider and needs an API key.

## Keys

| Keys | Does |
| --- | --- |
| **Ctrl+Space** (hold) | Talk; let go to type |
| **Ctrl+Space** (tap) | Hands-free; tap again to finish |
| **Super+Z** | Start or finish hands-free |
| **Esc** | Cancel, with the Wtype window focused |

Turn the first three on with **Set shortcut** in Settings; your desktop may let
you choose other keys. While they are on, other apps do not receive them. Add
these as custom shortcuts in your desktop's keyboard settings if you want them
(Settings in the app copies each command for you):

| Command | Does |
| --- | --- |
| `wtype-voice --toggle` | Start or finish dictation |
| `wtype-voice --paste-last` | Paste the last dictation again |
| `wtype-voice --edit-selection` | Change the highlighted text by voice |

## Privacy

Audio and text stay on your computer. Nothing is sent anywhere unless you set up
a remote provider yourself. The archive is off until you turn it on. Details:
[docs/linux/PRIVACY.md](docs/linux/PRIVACY.md).

## Status

Early. Recognition and the window are covered by automated tests and tried with
synthetic speech, on one machine: Ubuntu 26.04, GNOME, x86_64. The other systems
above have not been tried, and neither has ARM. The one-line installer has only
been dry-run with stand-in tools, not on a fresh system. Global shortcuts, typing into
other apps and reading highlighted text still need testing on real desktops.
Where a desktop has no global shortcuts, bind `wtype-voice --toggle` to a key.

## Credits and license

Wtype is based on [Notype](https://github.com/nishant-Tiwari24/notype) by
Nishant Tiwari and its contributors, which began as a fork of
[FreeFlow](https://github.com/zachlatta/freeflow) by Zach Latta.

The on-device engine, live floating slip, typewriter design and the features
above that build on them were added by Mrinall Samal.

[MIT license](LICENSE). See [ThirdPartyNotices.md](ThirdPartyNotices.md). Speech
model: NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0). Typefaces: Special Elite
(Apache 2.0), EB Garamond and Figtree (OFL).
