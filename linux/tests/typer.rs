#![cfg(all(feature = "desktop", target_os = "linux"))]
//! Keyboard delivery against a synthetic RemoteDesktop portal on a private bus:
//! `WTYPE_PORTAL_TEST=1 dbus-run-session --config-file=tests/session-bus.conf \
//!  -- cargo test --test typer -- --ignored`
//! Only the typing method is used, so no clipboard is read or written.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use wtype_voice::typer::{keysym, Method, State, Typer};
use zbus::{
    wire::{OwnedObjectPath, OwnedVariant, Variant},
    Connection,
};

type Dict = HashMap<String, OwnedVariant>;
const SESSION: &str = "/org/freedesktop/portal/desktop/session/mock/typing";

#[derive(Default)]
struct Log {
    keys: Vec<(i32, u32)>,
    restore_tokens: Vec<Option<String>>,
}
struct Portal {
    log: Arc<Mutex<Log>>,
}
struct Registry;

#[zbus::interface(name = "org.freedesktop.host.portal.Registry")]
impl Registry {
    fn register(&self, _app_id: &str, _options: Dict) {}
}

fn text(value: &str) -> OwnedVariant {
    Variant::from(value).try_to_owned().unwrap()
}

async fn respond(
    connection: &Connection,
    header: &zbus::message::Header<'_>,
    options: &Dict,
    results: Dict,
) -> zbus::fdo::Result<OwnedObjectPath> {
    let sender = header
        .sender()
        .unwrap()
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let token = <&str>::try_from(&options["handle_token"]).unwrap();
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    connection
        .emit_signal(
            None::<&str>,
            path.as_str(),
            "org.freedesktop.portal.Request",
            "Response",
            &(0u32, results),
        )
        .await?;
    Ok(path.try_into().unwrap())
}

#[zbus::interface(name = "org.freedesktop.portal.RemoteDesktop")]
impl Portal {
    async fn create_session(
        &self,
        options: Dict,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let results = Dict::from([("session_handle".into(), text(SESSION))]);
        respond(connection, &header, &options, results).await
    }
    async fn select_devices(
        &self,
        session: OwnedObjectPath,
        options: Dict,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        assert_eq!(session.as_str(), SESSION);
        assert_eq!(
            u32::try_from(&options["types"]).unwrap(),
            1,
            "keyboard only"
        );
        assert_eq!(u32::try_from(&options["persist_mode"]).unwrap(), 2);
        let token = options
            .get("restore_token")
            .map(|v| <&str>::try_from(v).unwrap().to_owned());
        self.log.lock().unwrap().restore_tokens.push(token);
        respond(connection, &header, &options, Dict::new()).await
    }
    async fn start(
        &self,
        _session: OwnedObjectPath,
        _parent: String,
        options: Dict,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let results = Dict::from([
            (
                "devices".into(),
                Variant::from(1u32).try_to_owned().unwrap(),
            ),
            ("restore_token".into(), text("synthetic-token")),
        ]);
        respond(connection, &header, &options, results).await
    }
    fn notify_keyboard_keysym(
        &self,
        session: OwnedObjectPath,
        _options: Dict,
        keysym: i32,
        state: u32,
    ) {
        assert_eq!(session.as_str(), SESSION);
        self.log.lock().unwrap().keys.push((keysym, state));
    }
}

fn wait_ready(typer: &Typer) {
    let start = Instant::now();
    while typer.state() == State::Connecting && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(typer.state() == State::Ready);
}

#[tokio::test]
#[ignore = "Run only on a private D-Bus with WTYPE_PORTAL_TEST=1"]
async fn permission_is_remembered_and_text_is_typed_as_keys() {
    assert_eq!(std::env::var("WTYPE_PORTAL_TEST").as_deref(), Ok("1"));
    let log = Arc::new(Mutex::new(Log::default()));
    let _service = zbus::connection::Builder::session()
        .name("org.freedesktop.portal.Desktop")
        .serve_at(
            "/org/freedesktop/portal/desktop",
            Portal { log: log.clone() },
        )
        .serve_at("/org/freedesktop/portal/desktop", Registry)
        .build()
        .await
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let token = directory.path().join("data/typing.token");

    tokio::task::spawn_blocking(move || {
        let typer = Typer::start(token.clone());
        wait_ready(&typer);
        assert_eq!(std::fs::read_to_string(&token).unwrap(), "synthetic-token");
        let send = typer.sender().unwrap();
        assert!(send("Hi €\nok".into(), true, Method::Type));
        drop(typer);

        let again = Typer::start(token);
        wait_ready(&again);
    })
    .await
    .unwrap();

    let log = log.lock().unwrap();
    assert_eq!(
        log.restore_tokens,
        vec![None, Some("synthetic-token".into())],
        "the second launch must not ask again"
    );
    const SHIFT: i32 = 0xffe1;
    const RETURN: i32 = 0xff0d;
    let pressed: Vec<i32> = log
        .keys
        .iter()
        .filter(|(_, state)| *state == 1)
        .map(|(key, _)| *key)
        .collect();
    assert_eq!(
        pressed,
        vec![
            'H' as i32,
            'i' as i32,
            ' ' as i32,
            keysym('€'),
            // A newline inside the text must not send a chat message.
            SHIFT,
            RETURN,
            'o' as i32,
            'k' as i32,
            // "press enter"
            RETURN,
        ]
    );
    assert_eq!(keysym('€'), 0x0100_20ac);
    // Every key that went down came back up.
    for (key, _) in log.keys.iter().filter(|(_, s)| *s == 1) {
        assert!(log.keys.contains(&(*key, 0)));
    }
}
