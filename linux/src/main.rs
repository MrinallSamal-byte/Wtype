mod overlay;
mod ui;
use gtk::prelude::*;
fn main() -> gtk::glib::ExitCode {
    if std::env::args().any(|a| a == "--overlay") {
        return overlay::run();
    }
    if let Some(path) = std::env::var_os("TYPESLIP_BAR_SNAPSHOT") {
        return if overlay::snapshot(&path.to_string_lossy()) {
            gtk::glib::ExitCode::SUCCESS
        } else {
            gtk::glib::ExitCode::FAILURE
        };
    }
    typeslip::config::adopt_old_data();
    let arguments: Vec<String> = std::env::args().collect();
    let background = arguments.iter().any(|a| a == "--background");
    let app = gtk::Application::builder()
        .application_id("app.typeslip.linux")
        .build();
    // Any desktop keyboard shortcut can control a running Typeslip with these.
    const REMOTE: [(&str, &str); 3] = [
        ("--toggle", "toggle-recording"),
        ("--paste-last", "paste-last"),
        ("--edit-selection", "edit-selection"),
    ];
    let wanted = REMOTE
        .iter()
        .find(|(flag, _)| arguments.iter().any(|a| a == flag));
    if let Some((_, action)) = wanted {
        if app.register(None::<&gtk::gio::Cancellable>).is_ok() && app.is_remote() {
            app.activate_action(action, None);
            if let Some(connection) = app.dbus_connection() {
                let _ = connection.flush_sync(None::<&gtk::gio::Cancellable>);
            }
            return gtk::glib::ExitCode::SUCCESS;
        }
    }
    app.connect_activate(move |app| {
        if let Some(window) = app.windows().first() {
            window.present();
        } else {
            ui::build(app, background);
        }
    });
    // Arguments are handled above; GTK would reject the ones it does not know.
    app.run_with_args(&["typeslip"])
}
