<p align="center">
  <img src="docs/logo.svg" alt="Windows logo" width="150">
</p>

<h1 align="center">windows 95 vpn (mzvpn)</h1>

<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Rust-2021-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow?style=flat-square" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Windows-x64-0078D6?style=flat-square&logo=windows&logoColor=white" alt="Windows x64">
  <img src="https://img.shields.io/badge/Linux-x64-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux x64">
  <a href="https://github.com/wafladev/mzvpn/actions/workflows/linux.yml"><img src="https://img.shields.io/github/actions/workflow/status/wafladev/mzvpn/linux.yml?branch=main&style=flat-square&logo=githubactions&logoColor=white&label=GitHub%20Actions" alt="GitHub Actions"></a>
</p>

`windows 95 vpn` is a desktop VPN client for Windows and Linux with a classic Windows 95 interface. It is written in Rust, uses egui for the interface and the sing-box tunnel core, and connects to Mozilla VPN (Firefox VPN) servers through a Firefox Account over HTTP/2 or HTTP/3.

The project is a Rust fork of [FoxyVPN](https://github.com/Vauth/FoxyVPN) and is not affiliated with Mozilla. A Firefox Account is required; the free Mozilla VPN plan includes 50 GB of traffic per month, renewed monthly.

## Screenshots

<p align="center">
  <img src="docs/screenshots/main.png" alt="Main window with the sign-in screen" width="360">
  &nbsp;&nbsp;&nbsp;
  <img src="docs/screenshots/signin.png" alt="Embedded Firefox Accounts sign-in window" width="360">
</p>

<p align="center">Main window and embedded Firefox Accounts sign-in window (Linux build).</p>

## Features

- Classic Windows 95 interface: custom title bar, bevelled controls, property-sheet tabs (general, settings, log), pixel icons.
- TUN mode and proxy-only mode.
- Server selection by country and city, plus a recommended location.
- HTTP/1.1, HTTP/2 and HTTP/3 outbound protocol selection.
- uTLS fingerprints for HTTP/1.1 and HTTP/2: Firefox, Chrome, Safari, iOS, Edge or randomized.
- DNS-over-HTTPS with system, Google, Cloudflare, Quad9 or custom providers.
- Optional TLS fragmentation (record, packet or combined), custom edge address and custom SNI.
- Upstream SOCKS5 or HTTP proxy support.
- Traffic counters, latency, exit IP and country, remaining quota display.
- Automatic proxy pass renewal and tunnel health checks.
- Windows: system tray icon (show window, connect or disconnect, quit); closing the window keeps the app in the tray.
- Linux: native build for X11 and Wayland; closing the window quits the app.

## Download

Prebuilt packages are published on the [Releases](https://github.com/wafladev/mzvpn/releases) page. Version 1.0.0 provides:

| Asset | Description |
|---|---|
| `windows95vpn-windows-x64.zip` | Windows x64 package: `windows95vpn.exe`, `sing-box.exe`, `wintun.dll`, `WebView2Loader.dll`, `windows95vpn.ico`, `readme.txt`, `LICENSE` |
| `windows95vpn.exe` | Standalone Windows executable; requires the other files from the Windows package in the same folder |
| `windows95vpn-linux-x64.tar.gz` | Linux x64 package: `windows95vpn`, `sing-box`, `windows95vpn.ico`, `readme.txt`, `LICENSE` |
| `windows95vpn-linux-x64` | Standalone Linux binary; `sing-box` must be placed in the same folder |

## Supported platforms

| OS | Status | Notes |
|---|---|---|
| Windows (x64) | Supported | TUN mode requests administrator rights through UAC |
| Linux (x64) | Supported | Built on Ubuntu 22.04; TUN mode requires root; no tray icon |
| macOS | Not supported | A separate port would be required |

Version 1.0.0 supports Windows x64 and Linux x64.

## Installation & Usage

### Windows

1. Download `windows95vpn-windows-x64.zip` and extract all files into one folder.
2. Run `windows95vpn.exe`. The Microsoft Edge WebView2 Runtime is required for the built-in sign-in window; it is preinstalled on Windows 10 and Windows 11 with Microsoft Edge.
3. Sign in with the Firefox Account used for Mozilla VPN.
4. Select a location and press connect. TUN mode requests administrator rights and restarts the app with a UAC prompt; proxy-only mode works without administrator rights.
5. While the app is running it stays in the system tray: the tray menu can show the window, connect or disconnect, and quit.

### Linux

Requirements: x86_64 desktop with X11 or Wayland, glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+). Runtime libraries for Debian and Ubuntu:

```sh
sudo apt install libgtk-3-0 libwebkit2gtk-4.1-0 libxkbcommon-x11-0 \
  libxcursor1 libxrandr2 libxi6 libx11-xcb1 libssl3
```

On Ubuntu 24.04 and newer the OpenSSL package is called `libssl3t64`. On Fedora install `gtk3`, `webkit2gtk4.1`, `libxkbcommon-x11`, `libXcursor`, `libXrandr`, `libXi` and `openssl-libs`; on Arch Linux install `gtk3`, `webkit2gtk-4.1`, `libxkbcommon-x11`, `libxcursor`, `libxrandr`, `libxi` and `openssl`.

```sh
tar -xzf windows95vpn-linux-x64.tar.gz
cd windows95vpn-linux-x64
./windows95vpn
```

- Proxy-only mode works as a regular user.
- TUN mode routes all system traffic through the tunnel and requires root rights: `sudo ./windows95vpn`.
- There is no system tray icon on Linux; closing the window quits the app.
- The sign-in window uses GTK 3 and WebKitGTK 4.1; external links open in the default browser with `xdg-open`.

### Usage

1. Start the app.
2. Sign in with a Firefox Account (email and password, or the built-in sign-in window).
3. Select a location on the general tab.
4. Press connect.

### Command-line options

| Option | Description |
|---|---|
| `--data-dir <path>` | Use a custom data directory |
| `--auto-connect` | Connect automatically after startup |
| `--browser-login` | Open the embedded sign-in window on startup |
| `--selftest` | Run built-in self-tests and exit |

### Environment variables

- `FOXY_SINGBOX`: path to the `sing-box` executable.
- `FOXY_WEBLOGIN_SELFTEST=1`: test hook for the sign-in window.

### Data directory

- Windows: `%APPDATA%\windows95vpn`
- Linux: `$XDG_DATA_HOME/windows95vpn` or `~/.local/share/windows95vpn`

| File | Purpose |
|---|---|
| `settings.json` | Application settings |
| `auth.json` | Stored Firefox Account tokens |
| `selection.json` | Selected country, city and server |
| `serverlist.json` | Cached server list |
| `foxy_config.json` | Cached remote configuration |
| `singbox-config.json` | Generated sing-box configuration |
| `bearer-token.txt` | Current proxy pass used by sing-box |
| `windows95vpn.log` | Application log |

## How it works

1. **Remote configuration.** On startup the app downloads the remote configuration (endpoints, request headers, relayer routes) from [Vauth/FoxyConfig](https://github.com/Vauth/FoxyConfig) and caches it in `foxy_config.json`. Built-in defaults are used when the network is unavailable.
2. **Sign-in.** Authentication goes through Firefox Accounts:
   - the embedded sign-in window loads the Firefox Accounts page (WebView2 on Windows, WebKitGTK on Linux) and receives the session token through the Firefox Accounts WebChannel protocol;
   - or the user signs in with email and password and confirms the login with a code or a link.

   The session is exchanged for OAuth tokens with the `profile` and `https://identity.mozilla.com/apps/vpn` scopes. Session endpoints are called with Hawk authentication.
3. **Server list.** Locations are loaded from Mozilla Remote Settings (the `vpn-serverlist` collection) and cached in `serverlist.json` for 6 hours. The selected country and city are resolved to an edge server host and port.
4. **Proxy pass.** The app requests a short-lived proxy pass (bearer token) from the Mozilla Guardian API (`/api/v1/fpn/token`). If required, it activates the VPN entitlement (`/api/v1/fpn/activate`) and reads the remaining traffic quota (`/api/v1/fpn/status`). The pass is renewed automatically before it expires.
5. **Tunnel.** The app generates a sing-box configuration and starts `sing-box` as a child process:
   - **TUN mode** (default): a system TUN interface with automatic routing, DNS interception and optional local network bypass. Requires administrator rights on Windows or root on Linux.
   - **Proxy-only mode**: a local mixed HTTP/SOCKS5 listener on `127.0.0.1:1080` (the port is configurable). Works without elevation.
   - Traffic exits through an HTTP/2 or HTTP/3 outbound with TLS, a uTLS fingerprint and dynamic bearer token authentication. An upstream SOCKS5 or HTTP proxy can be chained.
   - DNS uses the system resolver or DNS-over-HTTPS (Google, Cloudflare, Quad9 or a custom URL); bootstrap DNS is configurable. TLS fragmentation is available for restrictive networks.
6. **Control and monitoring.** The app uses the sing-box Clash API on `127.0.0.1:9090` for traffic counters and connection state. It measures latency through the local proxy, checks the exit IP and country through the configured exit-check endpoint (Cloudflare trace by default), displays quota usage and writes a log to the data directory.

## Built with

| Component | Technology |
|---|---|
| Language | Rust 2021 |
| GUI | egui / eframe 0.31 (OpenGL; X11 and Wayland on Linux) |
| HTTP client | reqwest with native-tls |
| Async runtime | Tokio |
| Sign-in window | wry 0.58: WebView2 on Windows, GTK 3 + WebKitGTK 4.1 on Linux |
| Tunnel core | sing-box (separate executable, bundled in release packages) |
| Windows integration | Win32 API (`windows-sys`), Wintun driver, system tray icon, UAC elevation |
| Linux integration | GTK 3, WebKitGTK 4.1, `xdg-open`, XDG data directories |
| External services | Firefox Accounts, Mozilla Guardian, Mozilla Remote Settings, Cloudflare trace, gstatic latency probe |

## Build from source

```sh
cargo build --release --locked
```

The binary is written to `target/release/windows95vpn` (`windows95vpn.exe` on Windows). `sing-box` is not built from this repository: place a compatible `sing-box` binary next to the app or point to it with the `FOXY_SINGBOX` environment variable. The bundled releases use a sing-box build with dynamic bearer token support and the HTTP outbound.

Linux build dependencies (Ubuntu 22.04):

```sh
sudo apt-get install -y pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libssl-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libxkbcommon-x11-dev libxcursor1 \
  libxrandr2 libxi6 libx11-xcb1 libgl1-mesa-dri libegl-mesa0
```

The GitHub Actions workflow in `.github/workflows/linux.yml` builds the Linux release binary and runs smoke tests of the main window and the sign-in window under Xvfb.

## Project structure

| Path | Purpose |
|---|---|
| `src/main.rs` | Entry point, runtime and command-line handling |
| `src/core.rs` | Application state, sign-in, connect and disconnect, renewal and health checks |
| `src/fxa.rs` | Firefox Accounts authentication, Hawk signing, OAuth tokens |
| `src/guardian.rs` | Guardian API client: proxy pass, entitlement, quota |
| `src/servers.rs` | Remote Settings server directory and server selection |
| `src/net.rs` | HTTP client, remote configuration, endpoint defaults |
| `src/config.rs` | sing-box configuration generation |
| `src/singbox.rs` | sing-box process management and Clash API traffic polling |
| `src/settings.rs` | Settings, data directory, validation |
| `src/ui.rs`, `src/win95.rs` | egui interface and Windows 95 widgets |
| `src/weblogin/` | Embedded Firefox Accounts sign-in window |
| `src/tray/` | Windows system tray icon |
| `src/win/` | Elevation, hidden console and process helpers |
| `src/selftest.rs` | Built-in self-tests |
| `docs/` | README assets: logo and screenshots |

## Credits & License

- Based on [FoxyVPN](https://github.com/Vauth/FoxyVPN) by Vauth.
- Remote configuration: [Vauth/FoxyConfig](https://github.com/Vauth/FoxyConfig).
- Tunnel core: [sing-box](https://github.com/SagerNet/sing-box), distributed under its own license.
- The project is licensed under the MIT License; see [LICENSE](LICENSE).
- Mozilla, Firefox, Firefox Accounts and Mozilla VPN are trademarks of the Mozilla Foundation. This project is not affiliated with or endorsed by Mozilla.
