use std::path::Path;
use std::process::{Command, Stdio};

const SIGTERM: i32 = 15;

extern "C" {
    fn geteuid() -> u32;
    fn kill(pid: i32, sig: i32) -> i32;
}

/// The Windows build attaches a hidden console so the tunnel child can be
/// stopped with Ctrl+Break; Linux does not need that and stops the child with
/// SIGTERM instead.
pub fn ensure_hidden_console() -> bool {
    false
}

/// Asks the tunnel process to shut down gracefully (SIGTERM on Linux).
pub fn send_ctrl_break(pid: u32) -> bool {
    unsafe { kill(pid as i32, SIGTERM) == 0 }
}

/// The Wintun driver only exists on Windows.
pub fn reset_wintun_driver() {}

pub fn is_elevated() -> bool {
    unsafe { geteuid() == 0 }
}

/// TUN mode needs root on Linux. Instead of trying to relaunch itself the
/// application explains how to start over with the needed rights; proxy-only
/// mode keeps working without root.
pub fn relaunch_elevated(_data_dir: &Path, _auto_connect: bool) -> Result<(), String> {
    Err("restart windows 95 vpn with sudo, or turn on proxy-only mode".into())
}

pub fn open_url(url: &str) -> bool {
    Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// Prints the message to stderr and, when a desktop dialog tool is available,
/// also shows it in a native dialog. Startup errors happen before the GUI
/// exists, so a console alone is not always visible.
pub fn show_error(title: &str, message: &str) {
    eprintln!("{title}: {message}");
    let candidates: [(&str, Vec<&str>); 2] = [
        ("zenity", vec!["--error", "--title", title, "--text", message]),
        ("kdialog", vec!["--error", message, "--title", title]),
    ];
    for (program, args) in candidates {
        if Command::new(program)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
        {
            return;
        }
    }
}
