//! Embedded Firefox Accounts sign-in window.
//!
//! The login page is loaded in a WebView2 window and driven through the same
//! WebChannel protocol the Android client uses: the page asks the host about
//! the browser state, and once the user finishes signing in it hands over the
//! 64 hex character session token. A session token is then exchanged for OAuth
//! tokens through the regular (non browser) endpoints.

use crate::win;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use serde::Deserialize;
use std::num::NonZeroIsize;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetSystemMetrics, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, ShowWindow,
    TranslateMessage, UnregisterClassW, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WNDCLASSW, WS_CAPTION, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_SYSMENU, WS_VISIBLE,
};

const WINDOW_TITLE: &str = "sign in to firefox accounts";
const WINDOW_CLASS: &str = "FoxyVpnWebLogin";
const WINDOW_WIDTH: i32 = 560;
const WINDOW_HEIGHT: i32 = 820;

#[derive(Debug, Clone, Default)]
pub struct LoginSession {
    pub token: String,
    pub email: String,
    pub uid: String,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The page handed over a usable session token.
    Session(LoginSession),
    /// The window went away before a token was captured.
    Closed,
    /// The sign-in window could not be shown (for example WebView2 is missing).
    Failed(String),
}

pub struct Handle {
    hwnd: Arc<AtomicIsize>,
}

impl Handle {
    pub fn close(&self) {
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.close();
    }
}

/// Opens the sign-in window on its own thread. The callback is invoked from
/// that thread exactly once (on success, cancel or failure).
pub fn open(
    url: String,
    user_agent: String,
    data_dir: std::path::PathBuf,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
) -> Result<Handle, String> {
    let hwnd = Arc::new(AtomicIsize::new(0));
    let slot = hwnd.clone();
    std::thread::Builder::new()
        .name("foxy-weblogin".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                unsafe { run_window(url, user_agent, data_dir, on_event.clone(), slot) }
            }));
            if result.is_err() {
                on_event(Event::Failed(
                    "the sign-in window stopped unexpectedly".into(),
                ));
            }
        })
        .map_err(|err| format!("could not open the sign-in window: {err}"))?;
    Ok(Handle { hwnd })
}

struct RawWindow(isize);

impl HasWindowHandle for RawWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(hwnd);
        let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) } as isize;
        handle.hinstance = NonZeroIsize::new(hinstance);
        let raw = RawWindowHandle::Win32(handle);
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientMessage {
    #[serde(default)]
    session_token: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    uid: String,
}

unsafe fn run_window(
    url: String,
    user_agent: String,
    data_dir: std::path::PathBuf,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
    slot: Arc<AtomicIsize>,
) {
    let hinstance = GetModuleHandleW(std::ptr::null());
    let class_name: Vec<u16> = WINDOW_CLASS.encode_utf16().chain(std::iter::once(0)).collect();
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(wnd_proc);
    wc.hInstance = hinstance;
    wc.hCursor = LoadCursorW(
        std::ptr::null_mut(),
        windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW,
    );
    wc.hbrBackground = (windows_sys::Win32::Graphics::Gdi::COLOR_WINDOW + 1) as isize
        as windows_sys::Win32::Graphics::Gdi::HBRUSH;
    wc.lpszClassName = class_name.as_ptr();
    if RegisterClassW(&wc) == 0 {
        on_event(Event::Failed(
            "could not create the sign-in window class".into(),
        ));
        return;
    }

    let title: Vec<u16> = WINDOW_TITLE
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForSystem();
    let scale = (dpi as f32 / 96.0).clamp(1.0, 3.0);
    let width = (WINDOW_WIDTH as f32 * scale).round() as i32;
    let height = (WINDOW_HEIGHT as f32 * scale).round() as i32;
    let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
    let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE | WS_CLIPCHILDREN;
    let hwnd = CreateWindowExW(
        0,
        class_name.as_ptr(),
        title.as_ptr(),
        style,
        x,
        y,
        width,
        height,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        hinstance,
        std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        on_event(Event::Failed(
            "could not create the sign-in window".into(),
        ));
        UnregisterClassW(class_name.as_ptr(), hinstance);
        return;
    }
    slot.store(hwnd as isize, Ordering::SeqCst);

    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let client_width = (client.right - client.left).max(1) as u32;
    let client_height = (client.bottom - client.top).max(1) as u32;

    let delivered = Arc::new(AtomicBool::new(false));
    let ipc_delivered = delivered.clone();
    let ipc_event = on_event.clone();
    let ipc_slot = slot.clone();

    let bounds = wry::Rect {
        position: wry::dpi::Position::Physical(wry::dpi::PhysicalPosition::new(0i32, 0i32)),
        size: wry::dpi::Size::Physical(wry::dpi::PhysicalSize::new(client_width, client_height)),
    };

    let mut context = wry::WebContext::new(Some(data_dir.join("webview2")));
    let mut builder = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_user_agent(&user_agent)
        .with_initialization_script(WEBCHANNEL_HOOK)
        .with_background_color((255, 255, 255, 255))
        .with_bounds(bounds)
        .with_navigation_handler(|target| {
            if trusted_target(&target) {
                true
            } else {
                win::open_url(&target);
                false
            }
        })
        .with_ipc_handler(move |request| {
            let Ok(message) = serde_json::from_str::<ClientMessage>(request.body()) else {
                return;
            };
            let Some(token) = normalize_token(&message.session_token) else {
                return;
            };
            if ipc_delivered.swap(true, Ordering::SeqCst) {
                return;
            }
            ipc_event(Event::Session(LoginSession {
                token,
                email: message.email.trim().to_string(),
                uid: message.uid.trim().to_string(),
            }));
            let hwnd = ipc_slot.load(Ordering::SeqCst);
            if hwnd != 0 {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
            }
        });

    if std::env::var_os("FOXY_WEBLOGIN_SELFTEST").is_some() {
        builder = builder.with_initialization_script(WEBCHANNEL_SELFTEST);
    }

    let webview = match builder.build_as_child(&RawWindow(hwnd as isize)) {
        Ok(webview) => webview,
        Err(err) => {
            on_event(Event::Failed(format!(
                "the browser engine could not start ({err}). please install the microsoft edge webview2 runtime."
            )));
            DestroyWindow(hwnd);
            slot.store(0, Ordering::SeqCst);
            UnregisterClassW(class_name.as_ptr(), hinstance);
            return;
        }
    };

    ShowWindow(hwnd, SW_SHOW);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    drop(webview);
    slot.store(0, Ordering::SeqCst);
    UnregisterClassW(class_name.as_ptr(), hinstance);
    if !delivered.load(Ordering::SeqCst) {
        on_event(Event::Closed);
    }
}

fn normalize_token(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"')
        .collect::<String>()
        .to_ascii_lowercase();
    if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(clean)
    } else {
        None
    }
}

fn trusted_target(raw: &str) -> bool {
    match url::Url::parse(raw) {
        Ok(parsed) => match parsed.scheme() {
            "http" | "https" => {
                let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
                host == "accounts.firefox.com"
                    || host.ends_with(".firefox.com")
                    || host == "mozilla.org"
                    || host.ends_with(".mozilla.org")
            }
            // about:blank, blob:, data: and friends belong to the page itself.
            _ => true,
        },
        Err(_) => true,
    }
}

/// Test-only helper: dispatches a synthetic WebChannel sign-in so the bridge
/// can be exercised without real credentials (enabled with
/// `FOXY_WEBLOGIN_SELFTEST=1`).
const WEBCHANNEL_SELFTEST: &str = r#"
(function () {
  if (window.__foxyTestScheduled) return;
  window.__foxyTestScheduled = true;
  setTimeout(function () {
    try {
      window.dispatchEvent(new CustomEvent('WebChannelMessageToChrome', { detail: {
        id: 'selftest',
        message: {
          messageId: '1',
          command: 'fxaccounts:login',
          data: {
            sessionToken: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
            email: 'selftest@example.invalid',
            uid: 'selftest'
          }
        }
      }}));
    } catch (e) {}
  }, 2500);
})();
"#;

/// `WebChannelMessageToChrome` events and expects answers on
/// `WebChannelMessageToContent`. The Android client answers these through a
/// JavaScript interface; here the same answer is dispatched by the hook itself
/// and the session token is forwarded through the wry IPC channel.
/// WebChannel bridge. The Firefox Accounts page talks to the "browser" through
/// `WebChannelMessageToChrome` events and expects answers on
/// `WebChannelMessageToContent`. The Android client answers these through a
/// JavaScript interface; here the same answer is dispatched by the hook itself
/// and the session token is forwarded through the wry IPC channel.
const WEBCHANNEL_HOOK: &str = r#"
(function () {
  if (window.__foxyChannelHooked) return;
  window.__foxyChannelHooked = true;

  function originOk() {
    try {
      var host = (window.location.hostname || '').toLowerCase();
      return host === 'accounts.firefox.com' || host === 'firefox.com' || host.slice(-12) === '.firefox.com';
    } catch (e) {
      return false;
    }
  }

  function reply(envelope, command, data) {
    try {
      var id = (envelope && envelope.id) || '';
      var messageId = (envelope && envelope.message && envelope.message.messageId) || '';
      var detail = { id: id, message: { messageId: messageId, command: command, data: data } };
      window.dispatchEvent(new CustomEvent('WebChannelMessageToContent', { detail: detail }));
      document.dispatchEvent(new CustomEvent('WebChannelMessageToContent', { detail: detail }));
    } catch (e) {}
  }

  function parse(event) {
    var detail = event && event.detail;
    if (typeof detail === 'string') {
      try { detail = JSON.parse(detail); } catch (e) { return null; }
    }
    return detail || null;
  }

  function onChannel(event) {
    if (!originOk()) return;
    var envelope = parse(event);
    if (!envelope || !envelope.message) return;
    var message = envelope.message;
    var command = message.command || '';
    var data = message.data || {};

    if (command === 'fxaccounts:fxa_status') {
      reply(envelope, command, { capabilities: {}, signedInUser: null });
    } else if (command === 'fxaccounts:can_link_account') {
      reply(envelope, command, { ok: true });
    } else if (command === 'fxaccounts:login' || command === 'fxaccounts:oauth_login') {
      var token = String(data.sessionToken || data.token || '').replace(/[\s"]/g, '').toLowerCase();
      if (/^[0-9a-f]{64}$/.test(token)) {
        try {
          window.ipc.postMessage(JSON.stringify({
            sessionToken: token,
            email: data.email || '',
            uid: data.uid || '',
            href: window.location.href
          }));
        } catch (e) {}
      }
      reply(envelope, command, { ok: true });
    } else if (message.messageId) {
      reply(envelope, command, { ok: true });
    }
  }

  window.addEventListener('WebChannelMessageToChrome', onChannel);
  document.addEventListener('WebChannelMessageToChrome', onChannel);
})();
"#;
