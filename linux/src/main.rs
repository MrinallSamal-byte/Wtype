mod overlay;
mod ui;
use gtk::prelude::*;
fn main() -> gtk::glib::ExitCode {
    if std::env::args().any(|a| a == "--overlay") {
        return overlay::run();
    }
    if let Some(path) = std::env::var_os("NOTYPE_BAR_SNAPSHOT") {
        return if overlay::snapshot(&path.to_string_lossy()) {
            gtk::glib::ExitCode::SUCCESS
        } else {
            gtk::glib::ExitCode::FAILURE
        };
    }
    let arguments: Vec<String> = std::env::args().collect();
    let background = arguments.iter().any(|a| a == "--background");
    let app = gtk::Application::builder()
        .application_id("so.notype.linux")
        .build();
    // `--toggle` lets any desktop keyboard shortcut control a running Notype.
    if arguments.iter().any(|a| a == "--toggle")
        && app.register(None::<&gtk::gio::Cancellable>).is_ok()
        && app.is_remote()
    {
        app.activate_action("toggle-recording", None);
        if let Some(connection) = app.dbus_connection() {
            let _ = connection.flush_sync(None::<&gtk::gio::Cancellable>);
        }
        return gtk::glib::ExitCode::SUCCESS;
    }
    app.connect_activate(move |app| {
        if let Some(window) = app.windows().first() {
            window.present();
        } else {
            ui::build(app, background);
        }
    });
    // Arguments are handled above; GTK would reject the ones it does not know.
    app.run_with_args(&["notype-linux"])
}
