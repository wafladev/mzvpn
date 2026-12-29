//! System tray icon and its context menu, implemented directly on Win32 so
//! the application needs no extra GUI dependencies.
//!
//! The tray lives on its own thread with its own hidden message window. It can
//! show the main window even while eframe is idle (a hidden winit window does
//! not receive paint messages, so the event loop would otherwise sleep).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{RedrawWindow, RDW_INTERNALPAINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, HMENU, LoadIconW, LoadImageW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, ShowWindow,
    TrackPopupMenu, TranslateMessage, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAYICON: u32 = WM_APP + 1;
const WM_TRAY_REFRESH: u32 = WM_APP + 2;

const ID_OPEN: usize = 1;
const ID_TOGGLE: usize = 2;
const ID_QUIT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// The main window should be shown and focused.
    Show,
    /// Connect or disconnect, depending on the current tunnel state.
    Toggle,
    /// The user asked to quit the application.
    Quit,
}

struct Shared {
    main: AtomicIsize,
    connected: AtomicBool,
    busy: AtomicBool,
    quit: AtomicBool,
    tooltip: Mutex<String>,
    events: Mutex<Sender<TrayEvent>>,
    icon: Mutex<PathBuf>,
    taskbar_created: std::sync::atomic::AtomicU32,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// Handle owned by the UI thread.
pub struct TrayHandle {
    shared: Arc<Shared>,
    events: Receiver<TrayEvent>,
    hwnd: isize,
}

impl TrayHandle {
    /// Starts the tray thread and adds the icon. Returns `None` when the shell
    /// refuses the icon (for example inside a service session).
    pub fn start(icon_path: &Path) -> Option<Self> {
        if SHARED.get().is_some() {
            return None;
        }
        let (tx, rx) = channel();
        let shared = Arc::new(Shared {
            main: AtomicIsize::new(0),
            connected: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            quit: AtomicBool::new(false),
            tooltip: Mutex::new("windows 95 vpn".to_string()),
            events: Mutex::new(tx),
            icon: Mutex::new(icon_path.to_path_buf()),
            taskbar_created: std::sync::atomic::AtomicU32::new(0),
        });
        if SHARED.set(shared.clone()).is_err() {
            return None;
        }

        let (ready_tx, ready_rx) = channel::<isize>();
        let path = icon_path.to_path_buf();
        std::thread::Builder::new()
            .name("foxyvpn-tray".into())
            .spawn(move || unsafe { run_tray(path, ready_tx) })
            .ok()?;

        let hwnd = ready_rx.recv_timeout(Duration::from_secs(3)).ok()?;
        if hwnd == 0 {
            return None;
        }
        Some(Self {
            shared,
            events: rx,
            hwnd,
        })
    }

    /// Remembers the HWND of the eframe window so the tray can show it.
    pub fn attach_main(&self, hwnd: isize) {
        if hwnd != 0 {
            self.shared.main.store(hwnd, Ordering::SeqCst);
        }
    }

    pub fn poll(&self) -> Vec<TrayEvent> {
        self.events.try_iter().collect()
    }

    /// Updates tooltip and the state used by the context menu.
    pub fn update(&self, tooltip: &str, connected: bool, busy: bool) {
        self.shared.connected.store(connected, Ordering::SeqCst);
        self.shared.busy.store(busy, Ordering::SeqCst);
        if let Ok(mut text) = self.shared.tooltip.lock() {
            if text.as_str() == tooltip {
                return;
            }
            text.clear();
            text.push_str(tooltip);
        }
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_TRAY_REFRESH, 0, 0);
        }
    }

    /// Removes the icon and stops the tray thread.
    pub fn stop(&self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// True once the user picked "Quit" in the tray menu.
pub fn quit_requested() -> bool {
    SHARED
        .get()
        .map(|shared| shared.quit.load(Ordering::SeqCst))
        .unwrap_or(false)
}

unsafe fn run_tray(icon_path: PathBuf, ready: Sender<isize>) {
    let hinstance = GetModuleHandleW(std::ptr::null());
    let class_name = wide_str("FoxyVPNTrayWindow");
    let taskbar_created = wide_str("TaskbarCreated");
    let taskbar_message = RegisterWindowMessageW(taskbar_created.as_ptr());
    if let Some(shared) = SHARED.get() {
        shared
            .taskbar_created
            .store(taskbar_message, Ordering::SeqCst);
    }

    let mut class: WNDCLASSW = std::mem::zeroed();
    class.lpfnWndProc = Some(wnd_proc);
    class.hInstance = hinstance;
    class.lpszClassName = class_name.as_ptr();
    RegisterClassW(&class);

    let title = wide_str("windows 95 vpn");
    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        title.as_ptr(),
        0,
        0,
        0,
        0,
        0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null(),
    );
    if hwnd.is_null() {
        let _ = ready.send(0);
        return;
    }

    add_icon(hwnd, &icon_path);
    let _ = ready.send(hwnd as isize);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe fn add_icon(hwnd: HWND, icon_path: &Path) {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAYICON;
    data.hIcon = load_icon(icon_path);
    set_tip(&mut data, "windows 95 vpn");
    for _ in 0..5 {
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

unsafe fn load_icon(path: &Path) -> *mut core::ffi::c_void {
    let wide = wide(path.as_os_str());
    let loaded = LoadImageW(
        std::ptr::null_mut(),
        wide.as_ptr(),
        IMAGE_ICON,
        0,
        0,
        LR_LOADFROMFILE | LR_DEFAULTSIZE,
    );
    if !loaded.is_null() {
        return loaded as *mut core::ffi::c_void;
    }
    LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
}

fn set_tip(data: &mut NOTIFYICONDATAW, text: &str) {
    data.szTip = [0; 128];
    for (slot, unit) in data.szTip.iter_mut().take(127).zip(text.encode_utf16()) {
        *slot = unit;
    }
}

unsafe fn delete_icon(hwnd: HWND) {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &data);
}

unsafe fn refresh_tip(hwnd: HWND, shared: &Shared) {
    let text = shared
        .tooltip
        .lock()
        .map(|value| value.clone())
        .unwrap_or_else(|_| "windows 95 vpn".to_string());
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_TIP;
    set_tip(&mut data, &text);
    Shell_NotifyIconW(NIM_MODIFY, &data);
}

unsafe fn show_main(shared: &Shared) {
    let main = shared.main.load(Ordering::SeqCst);
    if main == 0 {
        return;
    }
    let hwnd = main as HWND;
    ShowWindow(hwnd, SW_SHOW);
    ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
}

unsafe fn show_menu(hwnd: HWND, shared: &Shared) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    append(menu, MF_STRING, ID_OPEN, "open windows 95 vpn");
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    let connected = shared.connected.load(Ordering::SeqCst);
    let busy = shared.busy.load(Ordering::SeqCst);
    let label = if connected { "disconnect" } else { "connect" };
    append(
        menu,
        MF_STRING | if busy { MF_GRAYED } else { 0 },
        ID_TOGGLE,
        label,
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    append(menu, MF_STRING, ID_QUIT, "quit windows 95 vpn");

    let mut point = POINT { x: 0, y: 0 };
    GetCursorPos(&mut point);
    // Required so the menu closes when the user clicks elsewhere.
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
        point.x,
        point.y,
        0,
        hwnd,
        std::ptr::null(),
    ) as usize;
    DestroyMenu(menu);
    PostMessageW(hwnd, 0, 0, 0);

    if command != 0 {
        command_selected(command, shared);
    }
}

unsafe fn append(menu: HMENU, flags: u32, id: usize, text: &str) {
    let wide = wide_str(text);
    AppendMenuW(menu, flags, id, wide.as_ptr());
}

unsafe fn command_selected(command: usize, shared: &Shared) {
    match command {
        ID_OPEN => {
            show_main(shared);
            let _ = shared.events.lock().map(|tx| tx.send(TrayEvent::Show));
        }
        ID_TOGGLE => {
            show_main(shared);
            let _ = shared.events.lock().map(|tx| tx.send(TrayEvent::Toggle));
        }
        ID_QUIT => quit(shared),
        _ => {}
    }
}

unsafe fn quit(shared: &Shared) {
    shared.quit.store(true, Ordering::SeqCst);
    let main = shared.main.load(Ordering::SeqCst);
    if main == 0 {
        PostQuitMessage(0);
        return;
    }
    let hwnd = main as HWND;
    let _ = shared.events.lock().map(|tx| tx.send(TrayEvent::Quit));
    PostMessageW(hwnd, WM_CLOSE, 0, 0);
    // A hidden window never receives WM_PAINT, so nudge eframe once to let it
    // process the close request and shut the tunnel down cleanly.
    RedrawWindow(hwnd, std::ptr::null(), std::ptr::null_mut(), RDW_INTERNALPAINT);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(shared) = SHARED.get() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let taskbar_message = shared.taskbar_created.load(Ordering::SeqCst);
    if taskbar_message != 0 && msg == taskbar_message {
        // Explorer was restarted: the shell forgot every notification icon.
        if let Ok(path) = shared.icon.lock() {
            add_icon(hwnd, &path);
        }
        refresh_tip(hwnd, shared);
        return 0;
    }
    match msg {
        WM_TRAYICON => {
            match (lparam as u32) & 0xFFFF {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    show_main(shared);
                    let _ = shared.events.lock().map(|tx| tx.send(TrayEvent::Show));
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, shared),
                _ => {}
            }
            0
        }
        WM_TRAY_REFRESH => {
            refresh_tip(hwnd, shared);
            0
        }
        WM_COMMAND => {
            command_selected((wparam as u32 & 0xFFFF) as usize, shared);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            delete_icon(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn wide_str(value: &str) -> Vec<u16> {
    wide(std::ffi::OsStr::new(value))
}
