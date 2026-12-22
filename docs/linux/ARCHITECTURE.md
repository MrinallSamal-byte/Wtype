# Architecture

## Chosen stack and boundaries

Rust owns settings, provider transport, state and audio; GTK4 owns native widgets,
clipboard, application lifecycle and notifications. Core code builds without the
`desktop` feature. GTK default styling supplies theme/keyboard behavior; libadwaita
is deferred until interaction and supported-baseline verification, avoiding another
native dependency at this stage. No browser renderer is involved.

CPAL 0.15 uses ALSA on Linux. PipeWire/PulseAudio compatibility is through installed
ALSA plugins (default, pipewire or pulse device), **not a direct native PipeWire
backend**. This is a practical initial backend with direct ALSA fallback; native
Pulse/PipeWire source discovery and device identity remain work. libpulse's async
API was evaluated; it adds a separate event loop and cancellation lifecycle that
needs dedicated testing. Capture accepts f32/i16/u16, downmixes to mono at native
sample rate, bounds memory/time to 120 seconds and reports callback/device errors.

HTTP uses reqwest/rustls, finite timeouts, response-size limits and no redirects.
Only HTTPS and explicit loopback HTTP are accepted. Keys are bound to provider URL
so changing hosts never silently reuses another provider's key. No auto-retries of
potentially billable POSTs; retry is explicit through a new recording for now.

`Provider` is the test seam. `Lifecycle` generations reject stale completion and
`Session` reduces shortcut transitions. CPAL `Recorder` owns capture lifetime;
capture worker owns stream creation/destruction (GTK never waits for it);
portal adapter owns D-Bus session; GTK owns clipboard. Workers send results to the
main loop, which alone touches widgets. No user-content diagnostics are emitted.

GlobalShortcuts through zbus works only where the portal backend implements it.
The initial ashpd adapter was replaced because its shared connection made cancellation
of pending registration and owner-lifetime tests harder to isolate. The dedicated
connection now closes pending requests and sessions, validates both returned bindings,
tracks binding changes and fails closed on portal/session loss. A private D-Bus mock
exercises the actual protocol, including responses delivered before method replies.
User explicitly starts registration; desktop can approve/change/reject bindings.
X11 without this portal currently uses the same visible window fallback. No root,
uinput, shell-based capture, xdotool or permission changes.

`insertion.rs` uses opt-in AT-SPI focus events and a one-use delivery ticket captured
at recording start. A dedicated worker validates the unique bus owner/object, active
window ancestor, editable/sensitive/focused states, absence of selections/password
role, and unchanged text/caret before InsertText. It verifies the complete resulting
field afterward, never retries an ambiguous write, and preserves transcripts for
explicit Copy. GTK4 exposes SENSITIVE without ENABLED; requiring ENABLED incorrectly
rejects working GTK fields. A real GTK Wayland regression covers this compatibility.
Snapshots remain local and are not provider context. RPCs have finite deadlines.
There is no atomic compare-and-insert API; a late write or concurrent target change
is a documented remaining risk. No cross-window original-field delivery is claimed.

`tray.rs` implements StatusNotifierItem and dbusmenu using the existing zbus dependency.
GTK owns a GApplication hold for optional close-to-background, explicit Quit cleanup,
and launcher reopen. Native notification banners provide recording/progress and
Stop/Cancel actions without mapping a focus-stealing toplevel. GNOME does not expose
a universal nonactivating layer-shell overlay; native notifications obey desktop
visibility/duration/DND policy. The app does not use uinput or shell-based injection.
Tray watcher restart recovery and a permanent waveform overlay remain future work.

## References consulted

- [AT-SPI EditableText protocol](https://github.com/GNOME/at-spi2-core/blob/main/xml/EditableText.xml)
- [AT-SPI Accessible protocol](https://github.com/GNOME/at-spi2-core/blob/main/xml/Accessible.xml)
- [GTK AT-SPI state reporting](https://github.com/GNOME/gtk/blob/main/gtk/a11y/gtkatspicontext.c)
- [StatusNotifierItem specification](https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/StatusNotifierItem/)

- [Groq transcription API](https://console.groq.com/docs/speech-to-text)
- [Groq model catalog](https://console.groq.com/docs/models)
- [GTK Rust bindings](https://gtk-rs.org/gtk4-rs/stable/latest/docs/gtk4/)
- [CPAL backends and capture](https://docs.rs/cpal/latest/cpal/)
- [PulseAudio bindings](https://docs.rs/libpulse-binding/latest/libpulse_binding/)
- [GlobalShortcuts specification](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
- [ashpd GlobalShortcuts](https://docs.rs/ashpd/latest/ashpd/desktop/global_shortcuts/index.html)
- [Secret storage core](https://docs.rs/keyring-core/1.1.0/keyring_core/)
- [Explicit Secret Service store](https://docs.rs/dbus-secret-service-keyring-store/1.1.0/dbus_secret_service_keyring_store/)
- [Host portal identity registration](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html)

## Production hardening decisions

Native clients register `app.typeslip.linux` through the host Registry on the same
dedicated connection, before any shortcut request. The first real GNOME check
exposed this missing handshake despite the advertised GlobalShortcuts interface.
The installed desktop entry must have the matching ID. Older portals without the
Registry keep their legacy identity behavior; actual registration rejection fails
closed. Progress distinguishes identity, session creation and approval.

The RustSec audit found the standalone zvariant/zbus_names crates retired into
zbus 6. The adapter now uses zbus 6.8's native Variant types. Secret storage uses
keyring-core 1.1 plus the explicit maintained dbus-secret-service-keyring-store
1.1, keeping the same service, username and default target attributes. Bus
authentication has a ten-second connection deadline; interactive keyring unlock
still needs manual verification. No plaintext, kernel-keyring or automatic store
selection fallback is compiled. See DEPENDENCIES.md for the updated inventory.

Shortcut recording state is separate from physical key-down latches, preventing
autorepeat from restarting capture after cancellation or a busy pipeline. Portal
disconnect clears latches because the old session can no longer deliver releases.
Changed bindings cancel an active recording. Desktop-approved combinations are
authoritative; a desktop may retain them when a client changes preferred triggers.

Configuration and history size bounds cover worst-case JSON escaping and check
one byte beyond the limit before parsing. A valid truncated prefix is never
accepted as a complete file. Credential writes reject two conflicting keys for a
shared provider URL before touching Secret Service. Save/delete operations are
serialized with dictation; no credentials or real user content enter tests.

Bindings use established compatible minor versions recorded in Cargo.lock. They
are not asserted to be the newest major versions. Updating them and checking
advisories/MSRV/licenses is part of release qualification.
