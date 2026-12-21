# Windows port coverage

The Windows client is developed against the existing macOS repository. The
main app's operating-system-specific services are separate, while the provider
defaults, shared prompts, transcript safeguards, original assets and letter
format are carried over from the original project.

| macOS surface | Windows equivalent |
| --- | --- |
| Menu bar, lifecycle, startup | Notification-area menu, single instance, reopen/settings, launch at login |
| Fourteen-step onboarding | Matching setup sequence with Windows microphone settings, shortcut recording and live provider test |
| Hold, tap, Paste Again, custom shortcuts | Native global hotkeys, optional keyboard hook for specific modifier sides and modifier-only chords, disable options, start delay, double-tap lock, hold-to-toggle, per-shortcut cleanup |
| Audio capture and overlay | PortAudio input, microphone selection, bounded WAV uploads, waveform, compact/pill overlay, timer, active/primary/individual display, alert sounds, volume, optional playback mute |
| Bluetooth microphone warmup | Explicitly enabled idle input stream on Windows; idle samples are discarded and normal capture remains the fallback |
| Speech and realtime transcription | Configurable OpenAI-compatible batch audio, language option, realtime WebSocket PCM, finalization timeout and file fallback |
| Cleanup and translation | Shared upstream system/command prompts, exact wording, output language, vocabulary, fallback models, rate-limit cooldown, prompt-echo and instruction-execution checks, subtitle/no-speech filtering |
| Context capture | UI Automation field context and optional in-memory window screenshot, independent vision model and desktop fallback, custom context prompt |
| Original-field and clipboard | Unicode input, native edit-control background replacement with verification, guarded UI Automation activation/focus restoration, conditional full OLE clipboard restore, clipboard-history controls |
| Edit Mode | Automatic selected-text editing, manual extra modifier, changed-selection safeguards and safe failure behavior |
| Submit command, voice routing and macros | Explicit optional trailing “press enter”, running-app destination matching, Google search, terminal verbatim routing, configurable exact voice macros |
| Run history and retry | Local session log, optional DPAPI-encrypted history, opt-in audio/context retention, raw and result copying, playback/seek, batch/cleanup retry, deletion, export |
| Prompt testing | Editable system and context prompts, explicit synthetic/sample cleanup tests and selected-image vision tests |
| Typewriter Box and Studio | Local searchable letter library, Recently Deleted, compatible glyph/block backups, original typeface, page styles, correction mode, machine/rail, lamp, sound/bell, animated composition, quick-letter widget |
| Typewriter composition and sharing | Structured text/title/table/diagram model response, Latin-script guard, markup-visible editor, plaintext, PDF, image and story exports |
| Updates and build diagnostics | Official GitHub metadata, Windows asset checksum and publisher validation, staged restart/replace for signed builds, source and portable packaging |

## Platform-specific boundaries

- The Mac Fn key and Apple's undocumented AirPods mode-switch controls are
  supplied by macOS. Windows uses Windows-visible keys and the selected shared
  microphone stream to serve the same dictation/warmup purpose.
- Windows protection levels and UI Automation support vary by target app.
  Original-field and selected-text operations deliberately fall back to an
  available transcript when the target cannot be reliably identified or verified.
- Official automatic updates require maintainers to publish a signed Windows
  release with a verified checksum. The local portable build is currently a
  development executable.

## Verification scope

Deterministic tests include shared prompt equivalence, synthetic audio and
provider payloads, loopback HTTP, fake realtime streaming, transient/retained
history, Win32 cross-process background insertion, shortcut parsing, clipboard
restoration sequence checks, letter data/export, and release metadata. The
desktop and frozen-app smoke tests initialize the interface, use synthetic
Typewriter letters, check UI Automation with a hidden synthetic control, and
exercise onboarding without requesting permissions or contacting live providers.

Live microphone/AI calls and app-specific interactive permission/input behavior
require manual verification with a tester's configured provider. The existing
macOS `make check` continues to run in the repository's macOS CI, alongside the
Windows checks and build.
