# windows 95 vpn (mzvpn)

`windows 95 vpn` is a desktop VPN client for Windows and Linux with a classic Windows 95 interface. It connects to Mozilla VPN (Firefox VPN) servers through a Firefox Account. The project is a Rust fork of [FoxyVPN](https://github.com/Vauth/FoxyVPN).

The project is not affiliated with Mozilla. A Firefox Account is required. The free Mozilla VPN plan includes 50 GB of traffic per month, renewed monthly.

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

## Platforms

| OS | Status | Notes |
|---|---|---|
| Windows (x64) | Supported | TUN mode requests administrator rights through UAC |
| Linux (x64) | Supported | Built on Ubuntu 22.04; TUN mode requires root; no tray icon |
| macOS | Not supported | A separate port would be required |

## Download

Prebuilt packages are published on the [Releases](https://github.com/wafladev/mzvpn/releases) page. Version 1.0.0 provides:

- `windows95vpn-windows-x64.zip`: Windows x64 package with `windows95vpn.exe`, `sing-box.exe`, `wintun.dll`, `WebView2Loader.dll`, `windows95vpn.ico`, `readme.txt` and `LICENSE`.
- `windows95vpn.exe`: standalone Windows executable. It needs `sing-box.exe`, `wintun.dll` and `WebView2Loader.dll` from the Windows package in the same folder.
- `windows95vpn-linux-x64.tar.gz`: Linux x64 package with `windows95vpn`, `sing-box`, `windows95vpn.ico`, `readme.txt` and `LICENSE`.
- `windows95vpn-linux-x64`: standalone Linux binary. `sing-box` must be placed in the same folder.

## Requirements

Windows:

- Windows 10 or Windows 11 (x64).
- Microsoft Edge WebView2 Runtime for the built-in sign-in window.
- All files from `windows95vpn-windows-x64.zip` in one folder.
- Administrator rights for TUN mode; proxy-only mode works as a regular user.

Linux:

- glibc 2.35 or newer (built on Ubuntu 22.04).
- GTK 3, WebKitGTK 4.1, libxkbcommon-x11, libxcursor, libxrandr, libxi, libX11-xcb and OpenSSL 3 runtime libraries.
- `sing-box` next to the `windows95vpn` binary.
- Root rights for TUN mode; proxy-only mode works as a regular user.

Both platforms: a Firefox Account and an internet connection.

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

## Usage

1. Start the app.
2. Sign in with a Firefox Account (email and password, or the built-in sign-in window).
3. Select a location on the general tab.
4. Press connect. In TUN mode the app restarts with elevated rights if needed.

Command-line options:

| Option | Description |
|---|---|
| `--data-dir <path>` | Use a custom data directory |
| `--auto-connect` | Connect automatically after startup |
| `--browser-login` | Open the embedded sign-in window on startup |
| `--selftest` | Run built-in self-tests and exit |

Environment variables:

- `FOXY_SINGBOX`: path to the `sing-box` executable.
- `FOXY_WEBLOGIN_SELFTEST=1`: test hook for the sign-in window.

## Data directory

- Windows: `%APPDATA%\windows95vpn`
- Linux: `$XDG_DATA_HOME/windows95vpn` or `~/.local/share/windows95vpn`

Main files:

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

## Credits and license

- Based on [FoxyVPN](https://github.com/Vauth/FoxyVPN) by Vauth.
- Remote configuration: [Vauth/FoxyConfig](https://github.com/Vauth/FoxyConfig).
- Tunnel core: [sing-box](https://github.com/SagerNet/sing-box), distributed under its own license.
- The project is licensed under the MIT License; see [LICENSE](LICENSE).
- Mozilla, Firefox, Firefox Accounts and Mozilla VPN are trademarks of the Mozilla Foundation. This project is not affiliated with or endorsed by Mozilla.

## Status

Version 1.0.0 supports Windows x64 and Linux x64. macOS is not supported.
