//! Linux sign-in window: a GTK 3 window hosting a WebKitGTK web view through
//! `wry`. GTK runs on its own thread so the egui event loop stays untouched;
//! the window is closed by a short timer poll driven by the main loop.

use super::{
    normalize_token, trusted_target, ClientMessage, Event, LoginSession, WEBCHANNEL_HOOK,
    WEBCHANNEL_SELFTEST,
};
use gtk::glib;
use gtk::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use wry::WebViewBuilderExtUnix;

const WINDOW_TITLE: &str = "sign in to firefox accounts";
const WINDOW_WIDTH: i32 = 560;
const WINDOW_HEIGHT: i32 = 820;

pub struct Handle {
    close: Arc<AtomicBool>,
}

impl Handle {
    pub fn close(&self) {
        self.close.store(true, Ordering::SeqCst);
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
    data_dir: PathBuf,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
) -> Result<Handle, String> {
    let close = Arc::new(AtomicBool::new(false));
    let flag = close.clone();
    let callback = on_event.clone();
    std::thread::Builder::new()
        .name("w95-weblogin".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_window(url, user_agent, data_dir, callback, flag);
            }));
            if result.is_err() {
                on_event(Event::Failed(
                    "the sign-in window stopped unexpectedly".into(),
                ));
            }
        })
        .map_err(|err| format!("could not open the sign-in window: {err}"))?;
    Ok(Handle { close })
}

fn run_window(
    url: String,
    user_agent: String,
    data_dir: PathBuf,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
    close: Arc<AtomicBool>,
) {
    if gtk::init().is_err() {
        on_event(Event::Failed(
            "the sign-in window could not start: no graphical display was found".into(),
        ));
        return;
    }

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(WINDOW_TITLE);
    window.set_default_size(WINDOW_WIDTH, WINDOW_HEIGHT);
    window.set_position(gtk::WindowPosition::Center);
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    window.add(&container);
    window.show_all();

    let delivered = Arc::new(AtomicBool::new(false));
    let ipc_delivered = delivered.clone();
    let ipc_event = on_event.clone();

    let mut context = wry::WebContext::new(Some(data_dir.join("webview2")));
    let mut builder = wry::WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&url)
        .with_user_agent(&user_agent)
        .with_initialization_script(WEBCHANNEL_HOOK)
        .with_background_color((255, 255, 255, 255))
        .with_navigation_handler(|target| {
            if trusted_target(&target) {
                true
            } else {
                crate::win::open_url(&target);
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
        });

    if std::env::var_os("FOXY_WEBLOGIN_SELFTEST").is_some() {
        builder = builder.with_initialization_script(WEBCHANNEL_SELFTEST);
    }

    let webview = match builder.build_gtk(&container) {
        Ok(webview) => webview,
        Err(err) => {
            on_event(Event::Failed(format!(
                "the browser engine could not start ({err}). please install the webkit2gtk 4.1 runtime."
            )));
            return;
        }
    };

    let main_loop = glib::MainLoop::new(None, false);
    let quit_loop = main_loop.clone();
    window.connect_destroy(move |_| quit_loop.quit());

    // The web view closes itself either 100 ms after a close request (cancel
    // button, sign-in finished) or never, in which case the user closes the
    // window directly.
    let close_flag = close.clone();
    let timer_delivered = delivered.clone();
    let timer_window = window.clone();
    glib::timeout_add_local(Duration::from_millis(100), move || {
        if close_flag.load(Ordering::SeqCst) || timer_delivered.load(Ordering::SeqCst) {
            timer_window.close();
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });

    main_loop.run();

    drop(webview);
    drop(context);
    drop(window);
    if !delivered.load(Ordering::SeqCst) {
        on_event(Event::Closed);
    }
}
