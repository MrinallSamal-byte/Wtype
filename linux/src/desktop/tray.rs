//! There is no tray icon on Windows and macOS yet; closing the window quits.
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Toggle,
    Cancel,
    Quit,
    PasteLast,
}

pub fn start(
    _dispatch: impl Fn(Action) + Send + Sync + 'static,
    availability: impl Fn(bool) + Send + 'static,
) -> oneshot::Sender<()> {
    availability(false);
    oneshot::channel().0
}
