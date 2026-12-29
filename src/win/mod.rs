//! Platform helpers: elevation, external links, error dialogs and tunnel
//! process control.
//!
//! Windows talks to Win32 directly. Linux uses xdg-open, zenity/kdialog for
//! startup error dialogs and POSIX signals for the tunnel process.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
pub use unix::*;
