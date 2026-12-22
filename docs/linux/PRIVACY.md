# Privacy and data boundaries

There is no Typeslip server, telemetry, analytics, crash upload or automatic updater.
Starting the app opens no microphone, reads no API key and sends no provider call.
Microphone capture starts only from the Speak carriage, the tray, `--toggle`
or a shortcut the user enables.

## On-device recognition (default)

Audio is recognised by a local model while you speak and is never written to disk
or sent anywhere. Text cleanup, dictionary and snippets also run locally. No
network request is made unless **AI polish** is turned on or you use Edit Mode;
those send text, not audio, to the cleanup provider you configured. Nothing is
downloaded at run time.

Live words are passed to the floating bar, a child process of Typeslip, over a
private pipe. Usage totals (word count, dictation count, durations, active days)
are kept in `$XDG_DATA_HOME/typeslip/stats.json`. They contain no dictated text.

## Delivering text to other applications

With permission from the desktop's RemoteDesktop portal (keyboard only), Typeslip
sends key presses to the focused window. The desktop asks once; its restore token
is stored in `$XDG_DATA_HOME/typeslip/typing.token` (mode 0600). Revoke it in your
desktop's settings or delete the file.

* **Paste** (default) puts the text on the clipboard and primary selection, presses
  Shift+Insert, then restores the previous clipboard *text* after 1.5 seconds. To do
  so it reads the clipboard, holds it in memory and never stores or uploads it. If
  the clipboard holds an image or files, Typeslip types instead. Rich formats of
  copied text are not preserved, restoration may not work on every desktop, and
  clipboard managers may keep the dictated text.
* **Type** sends one key per character and never touches the clipboard.
* **Just copy** places the text on the clipboard.

Text goes to whatever has focus at that moment. Typeslip cannot tell which
application or field that is, including password fields.

## Recordings you choose to transcribe

A file you pick or drop on the window is decoded by the system's `ffmpeg`,
restricted to local files, and recognised on this computer. It is never sent to a
provider, typed into another window or added to the archive. Text is written to
disk only if you choose **Save as text**.

**Fix a word** stores the wrong and corrected words as one dictionary line in the
settings file.

## Editing highlighted text

Only when you run `typeslip --edit-selection`, Typeslip reads the highlighted
text (the primary selection) and sends it, with your spoken instruction and
dictionary words, to the text model you configured. With Ollama that stays on
this computer; with a remote provider it leaves it. The highlight is not stored.
If nothing new is highlighted, the desktop may still offer an earlier highlight,
so the floating bar shows the start of the text being edited.

## Kept in memory, and the Notes page

The last dictation is held in memory so it can be pasted again. A cancelled
recording's audio is held for one minute so the cancel can be undone, then
discarded. Neither is written to disk. The Notes page is saved as
`$XDG_DATA_HOME/typeslip/notes.txt` (mode 0600).

## Cloud recognition (optional)

On Stop, in-memory mono WAV audio, model and optional spoken language are sent to
the configured transcription URL. Cleanup sends the transcript, default/custom
instructions, vocabulary and output language to the configured cleanup URL. Edit
Mode adds the source text explicitly pasted into Typeslip. Optional spelling context
is also explicitly entered. No screen, selected text, window title or application
metadata is sent to providers. Output is untrusted text, never markup or executable code.

## Accessibility insertion (optional)

Automatic insertion is a separate, default-off opt-in. It subscribes to AT-SPI
focus state notifications. At recording start and delivery it reads the focused
field's text (up to 32 KB), caret, selection count, role and states for local change
detection. It skips Typeslip's own fields, password-role fields, selections, read-only
and unavailable fields. No names, window titles, screenshots or clipboard content
are read. The field snapshot is not used for AI context, persisted, or uploaded.
Owned snapshots/read-back buffers are zeroized on release; complete memory erasure
across D-Bus/GTK/allocator buffers cannot be guaranteed.

Insertion targets the same AT-SPI object and active ancestor window, validates
unchanged text/caret/focus, writes once, and compares the result. AT-SPI has no atomic
compare-and-insert transaction: an application may change between validation and
the write, and a timed-out write may still complete. Such results are unconfirmed,
retained, and never automatically retried. Check the destination before Copy.
No root access or input device access.

Exact wording with no translation or edit source bypasses cleanup. Empty audio
and empty transcription skip subsequent calls. No automatic request retry. Cancel
discards late provider results but cannot retract a request already received by a provider
or an accessibility write already sent. A completed/ambiguous insertion after Cancel
still retains its result and explicitly reports the outcome.
A cancellation observed after transcription prevents starting cleanup, and later
credential lookups are also skipped. An already-running blocking request or keyring
unlock cannot be forcibly interrupted. Providers have their own retention policies.

Settings: `$XDG_CONFIG_HOME/typeslip/settings.json` (default
`~/.config/typeslip/settings.json`). Includes provider URLs, vocabulary and custom
preferences, **never API keys**. Credentials live in the session's Secret Service
under service `app.typeslip.linux`, account = exact saved provider base URL. A missing
key is allowed for unauthenticated local providers; unavailable/locked Secret
Service reports an error. Keys can be deleted explicitly. Changing URLs leaves old
entries in the keyring; delete them through its manager if no longer needed.
The maintained explicit Secret Service adapter retains the previous `service`,
`username` and `target=default` search attributes. Conflicting new keys for an
identical provider URL are rejected before writing either key. Saves and deletions
are serialized with dictation; cross-system settings/keyring writes remain
non-transactional and partial failures are reported.

History: `$XDG_DATA_HOME/typeslip/history.json` (default
`~/.local/share/typeslip/history.json`). Off by default, at most 100 final texts, no
audio, source selection, prompt, context or raw transcript. Enabling is an explicit
opt-in. Disabling stops new saves; Clear removes entries. History is unencrypted
local data protected by filesystem access. Backups and snapshots may retain copies.
Directories are created 0700; atomic files are 0600 and synchronized. Invalid data
is not silently deleted. No recording temporary files, cache or diagnostic logs.
Settings are bounded to 512 KiB serialized; history to 20 MB serialized (at most
100 entries of 32,000 bytes each). The larger serialized limit accommodates JSON
escaping, not additional transcript retention.

Raw and final results remain in memory for recovery until replaced or the process
exits. Closing the window now hides it by default; Quit terminates the app and clears
in-memory results. Generic status notifications contain no dictated text. Tray and
notification actions can start/stop/cancel dictation; no audio starts on launch or close.
Explicit Copy replaces the clipboard. Clipboard managers and the destination
application may retain content. Keep the app open until pasting; clipboard offered
does not imply successful insertion.

Provider redirects are rejected to avoid credential/content relocation. Remote HTTP,
embedded URL credentials, query strings and fragments are rejected. Loopback HTTP
is allowed explicitly for local services. Provider errors expose status codes and
generic categories, never bodies, URLs, keys, audio or user text. No diagnostic
logger is installed. Secret strings use zeroizing wrappers where owned; full memory
zeroization across GTK, HTTP libraries and OS buffers is not guaranteed.
