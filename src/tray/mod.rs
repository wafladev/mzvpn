//! System tray icon. Windows uses a Win32 notification icon with its own
//! menu. Linux has no tray integration: the stub below keeps the rest of the
//! application free of conditionals and the window simply closes normally.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;
