use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK, SW_HIDE, SW_SHOWNORMAL};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CTRL_BREAK_EVENT: u32 = 1;

#[link(name = "kernel32")]
extern "system" {
    fn AllocConsole() -> i32;
    fn GetConsoleWindow() -> isize;
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
    fn GenerateConsoleCtrlEvent(event: u32, process_group_id: u32) -> i32;
}

/// Gives the process a hidden console so the tunnel child can be stopped with
/// Ctrl+Break instead of `taskkill /F`. A hard kill leaves the Wintun driver
/// holding the adapter name, which blocks every following connection until the
/// driver is restarted.
pub fn ensure_hidden_console() -> bool {
    unsafe {
        if GetConsoleWindow() == 0 {
            if AllocConsole() == 0 {
                return false;
            }
            let hwnd = GetConsoleWindow();
            if hwnd != 0 {
                windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(
                    hwnd as *mut core::ffi::c_void,
                    SW_HIDE,
                );
            }
        }
        // Keep Ctrl+Break aimed at the tunnel from terminating the app itself.
        SetConsoleCtrlHandler(None, 1);
        true
    }
}

/// Asks the tunnel process to shut down gracefully.
pub fn send_ctrl_break(pid: u32) -> bool {
    unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) != 0 }
}

/// Reloads the Wintun kernel driver. Used only after the tunnel failed to
/// create its adapter, when a previous hard kill left the adapter name busy.
pub fn reset_wintun_driver() {
    let sc = r"C:\Windows\System32\sc.exe";
    for action in ["stop", "start"] {
        let mut cmd = std::process::Command::new(sc);
        cmd.args([action, "wintun"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status();
    }
}


fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn is_elevated() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Relaunches this executable with administrator rights through the UAC prompt.
pub fn relaunch_elevated(data_dir: &Path, auto_connect: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("could not locate the executable: {e}"))?;
    let mut params = format!("--data-dir \"{}\"", data_dir.display());
    if auto_connect {
        params.push_str(" --auto-connect");
    }
    let verb = wide_str("runas");
    let file = wide(&exe.as_os_str());
    let params_w = wide_str(&params);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params_w.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    if result > 32 {
        Ok(())
    } else {
        Err(format!(
            "the elevation request was cancelled or failed (code {result})"
        ))
    }
}

pub fn open_url(url: &str) -> bool {
    let verb = wide_str("open");
    let file = wide_str(url);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    result > 32
}

pub fn show_error(title: &str, message: &str) {
    let title_w = wide_str(title);
    let message_w = wide_str(message);
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message_w.as_ptr(),
            title_w.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
