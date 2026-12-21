# Notype for Windows

Notype is a local, free desktop dictation and typewriter app. The Windows port
uses the same provider workflow and the original Notype fonts, icon, paper and
ink palette, with native Windows shortcuts, microphone capture, UI Automation,
clipboard and notification-area integration.

See [Windows port coverage](PARITY.md) for the macOS feature mapping, native
Windows equivalents and verification scope.

## Install and run

Use Windows 10 or 11 and Python 3.11 or later with Tcl/Tk and pip enabled.
From the repository root in PowerShell:

```powershell
python -m venv Windows\.venv
Windows\.venv\Scripts\python.exe -m pip install -r Windows\requirements.txt
Windows\.venv\Scripts\python.exe Windows\app.py
```

The first-run setup walks through provider credentials, microphone access,
shortcuts, optional context, Edit Mode, vocabulary, startup, overlay and a test
dictation. Use a [Groq API key](https://console.groq.com/keys) or an OpenAI-compatible
provider of your choice. The window can be closed to keep Notype running in
the notification area, reopened from the tray, or quit entirely.

## Dictation

- **Hold Ctrl+Shift+Space** to talk, then release to insert the result.
- **Tap Ctrl+Alt+Space** to start and stop a longer dictation.
- **Ctrl+Alt+V** sends the most recent successful transcription again.

Change or disable shortcuts in General settings. The shortcut recorder supports
individual modifier sides and modifier-only shortcuts such as Right Ctrl. Use
double-tap locking to keep a hold recording running or extend the hold shortcut
into a toggle shortcut. A configurable start delay and adjustable recording
overlay help avoid accidental starts and show recording progress. On Windows,
the Fn key is often handled by keyboard firmware, so Windows-visible keys make
better global shortcuts.

Notype can use context for names and technical words, preserve exact wording
globally or per shortcut, translate into a selected language, apply custom
vocabulary and cleanup prompts, use voice macros, route speech to running apps,
and submit with a spoken “press enter” when enabled. Automatic Edit Mode
transforms highlighted text with a spoken instruction. Manual Edit Mode uses
an additional modifier. Failed edits leave the original selection intact.

## Providers and input

The default speech model is `whisper-large-v3`, and the default cleanup model
is `openai/gpt-oss-20b` on Groq. Configure speech and cleanup endpoints, models,
keys and languages independently, including local OpenAI-compatible providers.
Remote endpoints require HTTPS. A speech key is reused only if the endpoint
matches. Optional realtime streaming uses the provider's transcription socket
and retains a local audio buffer for file-transcription fallback. A configured
fallback cleanup model handles model failures and rate-limit cooldowns.
The configurable audio size limit defaults to 24 MB to fit Groq file uploads;
recording stops at that limit, and supported devices capture speech-sized WAVs.

Windows UI Automation can capture limited nearby text, and the optional vision
context setting sends an active-window screenshot to the configured vision
model. Desktop screenshot fallback has a separate opt-in. Custom context and
cleanup prompts can be tested explicitly in the Prompt test dialog.

The automatic insertion path uses Unicode input or clipboard paste as appropriate.
Preserve clipboard restores the full clipboard data object when possible, unless
the user copied something else in the meantime. Windows clipboard-history
participation is separately configurable. Original-field insertion verifies the
field and text state, uses undoable background writes for supported Win32 edit
controls, or safely reactivates and rechecks UI Automation controls before
input. A changed, protected, inaccessible or uncertain field leaves the result
available through Paste Again. Elevated applications may need manual copying.

## Typewriter

The Letters tab keeps a local library of paper letters, each with a 3,000-glyph
limit. Speak into a letter to compose prose, headings, tables and diagrams. Use
strike-through or erase correction, paper formats and tones, ink, ribbon, scale,
margins, stamps and flowers. The desk includes a typewriter machine, sound and
bell controls, lamp settings, a floating quick-letter widget, search and Recently
Deleted. Letters autosave locally, and can be copied, backed up, restored,
imported from a Mac Typewriter JSON backup, and exported to text, PDFs and
paper or story images.

## Privacy and local storage

- Credentials are session-only unless you choose Windows Credential Manager.
- Audio goes directly to the configured speech provider; enabled cleanup and
  context go directly to the configured text provider. The warm-microphone option
  explicitly keeps your selected input stream open between recordings, discarding
  idle frames. It may affect Bluetooth playback and battery life.
- Dictation history stays in memory by default. Optional saved Run log entries use
  Windows user encryption (DPAPI) at `%LOCALAPPDATA%\Notype`. Audio and captured
  context are retained only when independently enabled. Older retained audio and
  screenshots are trimmed to bound storage. Run log supports raw/result copying,
  playback, retry, individual deletion and clearing all history.
- User-authored Typewriter letters are locally autosaved. Preferences, user-entered
  prompts and vocabulary live under `%LOCALAPPDATA%\Notype`.
- The optional playback-mute setting restores the audio state Notype changed when
  dictation ends. Launch at login is an opt-in current-user startup registration.

The Windows client uses the OS-supported microphone stream for low-latency
warmup. Apple's proprietary AirPods mode switch is macOS-specific. Windows
update checks use the official GitHub release metadata. Automatic installation
requires an official Windows release asset, checksum and matching valid Windows
publisher signature. Development binaries are unsigned.

## Build a portable executable

```powershell
Windows\.venv\Scripts\python.exe -m pip install pyinstaller
./Windows/build.ps1 -Python (Resolve-Path Windows\.venv\Scripts\python.exe).Path -SelfTest
```

Open `Windows\dist\Notype-Windows.exe`. The build includes the original Notype
assets, dependency license metadata, and a synthetic self-test. To run the
self-test directly, use `Notype-Windows.exe --self-test` from a terminal.

Install the built executable for the current Windows user, with a Start Menu
shortcut and optional desktop shortcut:

```powershell
./Windows/install.ps1 -DesktopShortcut
```

## Verification

```powershell
Windows\.venv\Scripts\python.exe -m unittest discover -s Windows -p 'test_*.py'
Windows\.venv\Scripts\python.exe Windows\app.py --self-test
```

The tests use synthetic provider payloads, a loopback HTTP provider, a fake
realtime socket, encrypted synthetic run history, and a hidden native Windows
edit control. Manual Windows testing with microphone access and a test provider
key should cover:

- Hold, toggle, double-tap lock, modifier-only shortcuts, paste again and manual
  Edit Mode in Notepad, a browser form and an Electron editor.
- Audio permissions, microphone selection, warmup, recording overlay, mute,
  realtime fallback, custom providers, exact wording and language.
- Voice macros, original-field background insertion and focus restoration,
  changed-selection handling, clipboard restoration, password controls and an
  explicitly enabled submit command.
- Optional screenshot context, credential storage, Run log retention/retries,
  Typewriter dictation and import/export, startup and update verification.
