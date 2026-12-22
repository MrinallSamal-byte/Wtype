# Wtype

**Offline voice typing for Linux.** Hold a key, talk, let go, and your words are
typed where the cursor is. Speech is recognised on your own computer: no account,
no word limit, no telemetry.

by **Mrinall Samal**

![The floating slip while listening, and stamped once the text is typed](docs/images/wtype-slip.png)

## Features

**Dictation**

* Live words on a floating paper slip while you speak.
* Hold to talk, or tap once for hands-free.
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

Open **Wtype** from your app launcher and follow the getting-started note.
Remove it with `./install.sh --uninstall`.

## Keys

The talk key is set inside the app. Add these as custom shortcuts in your
desktop's keyboard settings if you want them (Settings in the app copies each
command for you):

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
above have not been tried, and neither has ARM. Global shortcuts, typing into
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
