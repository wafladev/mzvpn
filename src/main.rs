#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod config;
mod core;
mod fxa;
mod guardian;
mod icon;
mod net;
mod selftest;
mod servers;
mod settings;
mod singbox;
mod tray;
mod ui;
mod weblogin;
mod win;
mod win95;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data_dir = settings::data_dir_from_args(&args);

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(4)
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            win::show_error("windows 95 vpn", &format!("could not start the runtime: {err}"));
            return;
        }
    };
    let handle = rt.handle().clone();

    if args.iter().any(|arg| arg == "--selftest") {
        let code = selftest::run(data_dir, &rt);
        std::process::exit(code);
    }

    icon::ensure_icon_files(&data_dir);

    let core = match core::AppCore::new(data_dir.clone(), handle) {
        Ok(core) => core,
        Err(err) => {
            win::show_error("windows 95 vpn", &format!("could not start windows 95 vpn:\n{err}"));
            return;
        }
    };

    std::thread::Builder::new()
        .name("foxyvpn-runtime".into())
        .spawn(move || {
            rt.block_on(std::future::pending::<()>());
        })
        .ok();

    let auto_connect = args.iter().any(|arg| arg == "--auto-connect");
    if args.iter().any(|arg| arg == "--browser-login") {
        core.start_browser_login();
    }
    if let Err(err) = ui::run(core.clone(), auto_connect) {
        win::show_error("windows 95 vpn", &format!("the interface stopped:\n{err}"));
    }
    core.shutdown();
}
