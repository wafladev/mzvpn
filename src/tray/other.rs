use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// The main window should be shown and focused.
    Show,
    /// Connect or disconnect, depending on the current tunnel state.
    Toggle,
    /// The user asked to quit the application.
    Quit,
}

/// Placeholder tray handle: the Linux build has no system tray icon.
pub struct TrayHandle;

impl TrayHandle {
    /// Always returns `None`, so the interface knows there is no tray to hide
    /// into and closing the window quits the application.
    pub fn start(_icon_path: &Path) -> Option<Self> {
        None
    }

    pub fn attach_main(&self, _hwnd: isize) {}

    pub fn poll(&self) -> Vec<TrayEvent> {
        Vec::new()
    }

    pub fn update(&self, _tooltip: &str, _connected: bool, _busy: bool) {}

    pub fn stop(&self) {}
}

pub fn quit_requested() -> bool {
    false
}
