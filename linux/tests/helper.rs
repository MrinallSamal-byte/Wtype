//! Delivery through a keyboard tool, with stand-ins for xdotool and xclip.
//! One test only: it changes this process's environment.
#![cfg(all(feature = "desktop", target_os = "linux"))]

use std::{os::unix::fs::PermissionsExt, time::Duration};
use wtype_voice::typer::{Method, State, Tool, Typer};

#[test]
fn x11_sessions_are_typed_into_with_xdotool_and_the_clipboard_is_restored() {
    assert_eq!(Tool::suited("x11", "XFCE"), Some(Tool::Xdotool));
    assert_eq!(Tool::suited("wayland", "sway"), Some(Tool::Wtype));
    assert_eq!(Tool::suited("wayland", "ubuntu:GNOME"), None);
    assert_eq!(Tool::suited("wayland", "KDE"), None);
    assert_eq!(Tool::suited("tty", ""), None);

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().display().to_string();
    let script = |name: &str, body: String| {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("xdotool", format!("echo \"$*\" >> {root}/keys"));
    script(
        "xclip",
        format!(
            "if [ \"$3\" = -in ]; then cat > {root}/$2; elif [ \"$5\" = TARGETS ]; then echo UTF8_STRING; else cat {root}/$2; fi"
        ),
    );
    std::fs::write(dir.path().join("clipboard"), "what was there").unwrap();
    let path = format!("{root}:{}", std::env::var("PATH").unwrap_or_default());
    std::env::set_var("PATH", path);
    std::env::set_var("XDG_SESSION_TYPE", "x11");

    let typer = Typer::start(dir.path().join("typing.token"));
    for _ in 0..100 {
        if typer.state() == State::Ready {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let paste = typer.sender().expect("ready without any permission");
    assert!(paste("dictated words".into(), true, Method::Paste));
    let typed = typer.sender().unwrap();
    assert!(typed("one\ntwo".into(), false, Method::Type));
    std::thread::sleep(Duration::from_millis(1800));

    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
    assert_eq!(
        read("keys").lines().collect::<Vec<_>>(),
        [
            "key --clearmodifiers shift+Insert",
            "key --clearmodifiers Return",
            "type --clearmodifiers --delay 2 -- one",
            "key --clearmodifiers shift+Return",
            "type --clearmodifiers --delay 2 -- two",
        ]
    );
    assert_eq!(read("clipboard"), "what was there");
}
