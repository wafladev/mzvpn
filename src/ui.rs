//! windows 95 vpn interface with a classic Windows 95 look: navy title bar,
//! gray bevelled controls, pixel icons and property-sheet tabs. All interface
//! text is intentionally lowercase.

use crate::core::AppCore;
use crate::servers::{display_name, VpnCountry};
use crate::settings::Settings;
use crate::tray::{self, TrayEvent};
use crate::win95::{self, Icon};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Frame, Margin, RichText};
#[cfg(windows)]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::time::Duration;

const WINDOW_TITLE: &str = "windows 95 vpn";

/// Lowercases user-facing strings (errors, notices, server-provided names,
/// log lines) so that everything in the interface stays lowercase.
fn low(text: impl AsRef<str>) -> String {
    text.as_ref().to_lowercase()
}

pub fn run(core: Arc<AppCore>, auto_connect: bool) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([540.0, 660.0])
            .with_min_inner_size([468.0, 560.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_title(WINDOW_TITLE)
            .with_icon(Arc::new(egui::IconData {
                rgba: crate::icon::rgba(),
                width: crate::icon::SIZE,
                height: crate::icon::SIZE,
            })),
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            let app = Win95VpnApp::new(core, cc, auto_connect);
            Ok(Box::new(app))
        }),
    )
}

struct Win95VpnApp {
    core: Arc<AppCore>,
    settings: Settings,
    settings_error: String,
    applied_theme: String,
    tray: Option<tray::TrayHandle>,
    tray_status: String,
    quitting: bool,
    tab: usize,
    title_logo: egui::TextureHandle,
    login_logo: egui::TextureHandle,
}

impl Win95VpnApp {
    fn new(core: Arc<AppCore>, cc: &eframe::CreationContext<'_>, auto_connect: bool) -> Self {
        let snapshot = core.snapshot();
        let settings = snapshot.settings.clone();
        win95::install_fonts(&cc.egui_ctx);
        win95::apply_style(&cc.egui_ctx);
        // Windows 95 logo artwork from `assets/windows-95-logo.svg` (via icon.rs).
        let title_logo = cc.egui_ctx.load_texture(
            "w95-title-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [crate::icon::TITLE_W, crate::icon::TITLE_H],
                crate::icon::TITLE_RGBA,
            ),
            egui::TextureOptions::NEAREST,
        );
        let login_logo = cc.egui_ctx.load_texture(
            "w95-login-logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [crate::icon::LOGIN_W, crate::icon::LOGIN_H],
                crate::icon::LOGIN_RGBA,
            ),
            egui::TextureOptions::NEAREST,
        );
        let mut app = Self {
            core,
            settings: settings.clone(),
            settings_error: String::new(),
            applied_theme: settings.theme,
            tray: None,
            tray_status: String::new(),
            quitting: false,
            tab: 0,
            title_logo,
            login_logo,
        };
        app.core.start_init();
        let icon_path = std::path::Path::new(&snapshot.data_dir).join("windows95vpn.ico");
        app.tray = tray::TrayHandle::start(&icon_path);
        if auto_connect && snapshot.signed_in {
            app.core.connect();
        }
        app
    }

    // ------------------------------------------------------------------
    // Login screen
    // ------------------------------------------------------------------

    fn login_ui(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        win95::page(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let (logo_rect, _) = ui.allocate_exact_size(vec2(128.0, 107.0), egui::Sense::hover());
                win95::bevel(ui.painter(), logo_rect, false, win95::WHITE);
                let inner = egui::Rect::from_center_size(
                    logo_rect.center(),
                    vec2(crate::icon::LOGIN_W as f32, crate::icon::LOGIN_H as f32),
                );
                ui.painter().image(
                    self.login_logo.id(),
                    inner,
                    egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("sign in with your firefox account")
                            .font(win95::bold_font(15.0))
                            .color(win95::BLACK),
                    );
                    ui.add_space(5.0);
                    ui.add(
                        egui::Label::new("the same account used by mozilla vpn on your other devices.")
                            .wrap(),
                    );
                });
            });

            ui.add_space(10.0);
            win95::divider(ui);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                win95::draw_icon(ui.painter(), r, Icon::Key, true);
                ui.add_space(1.0);
                ui.add(
                    egui::Label::new(
                        "a secure sign-in window opens here, so two-factor codes and browser checks work as usual.",
                    )
                    .wrap(),
                );
            });

            ui.add_space(14.0);

            if state.browser_open {
                win95::busy_row(ui, "waiting for you to finish signing in...");
                ui.add_space(10.0);
                if win95::button(
                    ui,
                    "cancel sign-in",
                    Some(Icon::Stop),
                    vec2(150.0, 28.0),
                    true,
                ) {
                    self.core.cancel_browser_login();
                }
            } else {
                let label = if state.busy {
                    "finishing sign-in..."
                } else {
                    "sign in with firefox"
                };
                if win95::default_button(
                    ui,
                    label,
                    Some(Icon::User),
                    vec2(ui.available_width(), 34.0),
                    !state.busy,
                ) {
                    self.core.start_browser_login();
                }
                if state.busy {
                    ui.add_space(10.0);
                    win95::busy_row(ui, "waiting for firefox accounts...");
                }
            }

            if !state.error.is_empty() {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    win95::draw_icon(ui.painter(), r, Icon::Info, true);
                    ui.add_space(1.0);
                    ui.add(egui::Label::new(RichText::new(low(&state.error)).color(win95::RED)).wrap());
                });
            }
            if !state.notice.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(low(&state.notice)).color(win95::SHADOW));
            }

            ui.add_space(10.0);
            win95::divider(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                win95::draw_icon(ui.painter(), r, Icon::Computer, true);
                ui.add_space(1.0);
                let footer_hint = if cfg!(windows) {
                    "windows 95 vpn stays in the system tray while it is connected."
                } else {
                    "windows 95 vpn runs as a regular desktop window on linux; closing it quits the app."
                };
                ui.add(
                    egui::Label::new(RichText::new(footer_hint).small().color(win95::SHADOW)).wrap(),
                );
            });
        });
    }

    // ------------------------------------------------------------------
    // Main (signed in) screen with property-sheet tabs
    // ------------------------------------------------------------------

    fn main_ui(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        let labels = ["general", "settings", "log"];
        let strip = win95::begin_tabs(ui, &mut self.tab, &labels);
        let tab = self.tab;
        win95::page(ui, |ui| match tab {
            1 => self.settings_tab(ui),
            2 => self.log_tab(ui, state),
            _ => self.general_tab(ui, state),
        });
        win95::end_tabs(ui, &strip);
    }

    fn general_tab(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        self.location_ui(ui, state);
        ui.add_space(8.0);
        self.connection_ui(ui, state);
    }

    fn location_ui(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        let core = self.core.clone();
        win95::group_box(ui, "location", Some(Icon::Globe), |ui| {
            let countries: Vec<VpnCountry> = state.countries.clone();
            let selected_code = state.selection.country_code.clone();
            let mut country_code = selected_code.clone();
            let mut city_code = state.selection.city_code.clone();
            let mut country_changed = false;

            let selected_label = countries
                .iter()
                .find(|c| c.code.eq_ignore_ascii_case(&selected_code))
                .map(|c| low(display_name(c)))
                .unwrap_or_else(|| {
                    if selected_code.is_empty()
                        || selected_code == crate::servers::RECOMMENDED_CODE
                    {
                        "recommended".into()
                    } else {
                        low(&selected_code)
                    }
                });
            let country_options: Vec<(String, String)> = countries
                .iter()
                .map(|c| (c.code.clone(), low(display_name(c))))
                .collect();

            ui.horizontal(|ui| {
                win95::label_cell(ui, "country", 60.0);
                let combo_w = (ui.available_width() - 86.0).max(120.0);
                if let Some(code) = win95::combo(
                    ui,
                    "country",
                    &selected_code,
                    &selected_label,
                    combo_w,
                    true,
                    &country_options,
                ) {
                    country_code = code;
                    country_changed = true;
                }
                if win95::button(
                    ui,
                    "refresh",
                    Some(Icon::Refresh),
                    vec2(80.0, win95::CTRL_H),
                    true,
                ) {
                    core.refresh_servers();
                }
            });

            if !countries.is_empty() {
                let cities: Vec<(String, String)> = countries
                    .iter()
                    .find(|c| c.code.eq_ignore_ascii_case(&country_code))
                    .map(|c| {
                        c.cities
                            .iter()
                            .map(|city| {
                                let name = if city.name.trim().is_empty() {
                                    low(&city.code)
                                } else {
                                    low(&city.name)
                                };
                                (city.code.clone(), name)
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if cities.len() > 1 {
                    ui.horizontal(|ui| {
                        win95::label_cell(ui, "city", 60.0);
                        let city_label = cities
                            .iter()
                            .find(|(code, _)| code == &city_code)
                            .map(|(_, name)| name.clone())
                            .unwrap_or_else(|| "automatic".into());
                        let mut city_options: Vec<(String, String)> =
                            vec![(String::new(), "automatic".into())];
                        city_options.extend(cities.iter().cloned());
                        let city_w = ui.available_width();
                        if let Some(code) = win95::combo(
                            ui,
                            "city",
                            &city_code,
                            &city_label,
                            city_w,
                            true,
                            &city_options,
                        ) {
                            city_code = code;
                        }
                    });
                } else {
                    city_code.clear();
                }
            }

            if country_changed {
                city_code.clear();
            }
            if country_code != selected_code || city_code != state.selection.city_code {
                core.set_selection(country_code, city_code);
            }

            if let Some(candidate) = &state.candidate {
                server_line(
                    ui,
                    &format!(
                        "{}:{}  ({})",
                        candidate.host, candidate.port, candidate.city_code
                    ),
                );
            } else if !state.selection.host.is_empty() {
                server_line(
                    ui,
                    &format!("{}:{}", state.selection.host, state.selection.port),
                );
            }
        });
    }

    fn connection_ui(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        win95::group_box(ui, "connection", Some(Icon::Lock), |ui| {
            let (label, icon, primary) = match state.tunnel.as_str() {
                "connected" => ("disconnect", Icon::Stop, false),
                "connecting" | "disconnecting" => ("cancel", Icon::Stop, false),
                _ => ("connect", Icon::Plug, true),
            };
            let size = vec2(ui.available_width(), 34.0);
            let clicked = if primary {
                win95::default_button(ui, label, Some(icon), size, true)
            } else {
                win95::button(ui, label, Some(icon), size, true)
            };
            if clicked {
                match state.tunnel.as_str() {
                    "connecting" | "connected" | "disconnecting" => self.core.disconnect(),
                    _ => {
                        if self.settings != state.settings {
                            match self.core.update_settings(self.settings.clone()) {
                                Ok(()) => self.settings_error.clear(),
                                Err(err) => {
                                    self.core.set_error(err.clone());
                                    self.settings_error = err;
                                    return;
                                }
                            }
                        }
                        self.core.connect();
                    }
                }
            }

            ui.add_space(7.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), egui::Sense::hover());
                win95::led(
                    ui.painter(),
                    pos2(r.center().x.round(), r.center().y.round()),
                    tunnel_led(&state.tunnel),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(tunnel_label(&state.tunnel))
                        .font(win95::bold_font(13.0))
                        .color(tunnel_text_color(&state.tunnel)),
                );
                if state.connected() && !state.exit_country.is_empty() {
                    ui.label(
                        RichText::new(format!("- {}", low(&state.exit_country)))
                            .color(win95::BLACK),
                    );
                }
            });

            if !state.admin && !self.settings.proxy_only {
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    win95::draw_icon(ui.painter(), r, Icon::Info, true);
                    ui.add_space(1.0);
                    let admin_hint = if cfg!(windows) {
                        "tun mode will ask for administrator rights."
                    } else {
                        "tun mode needs root rights; start with sudo or use proxy-only mode."
                    };
                    ui.add(
                        egui::Label::new(RichText::new(admin_hint).small().color(win95::SHADOW))
                            .wrap(),
                    );
                });
            }

            if !state.error.is_empty() {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(RichText::new(low(&state.error)).color(win95::RED).small())
                        .wrap(),
                );
            }
            if !state.notice.is_empty() && state.tunnel != "connected" {
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(RichText::new(low(&state.notice)).color(win95::SHADOW).small())
                        .wrap(),
                );
            }

            if state.connected() {
                ui.add_space(8.0);
                details_panel(ui, state);
            }

            if state.quota_limited {
                ui.add_space(6.0);
                let text = match (state.quota_remaining, state.quota_max) {
                    (Some(left), Some(max)) if max > 0 => {
                        format!(
                            "data remaining: {} of {}",
                            human_bytes(left),
                            human_bytes(max)
                        )
                    }
                    (Some(left), _) => format!("data remaining: {}", human_bytes(left)),
                    _ => "metered data plan".to_string(),
                };
                ui.label(RichText::new(text).small().color(win95::SHADOW));
            }
        });
    }

    // ------------------------------------------------------------------
    // Settings tab
    // ------------------------------------------------------------------

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let core = self.core.clone();
        let s = &mut self.settings;
        let settings_error = &mut self.settings_error;

        win95::group_box(ui, "connection", Some(Icon::Globe), |ui| {
            egui::Grid::new("w95-set-connection")
                .num_columns(2)
                .spacing([12.0, 7.0])
                .show(ui, |ui| {
                    ui.label("protocol");
                    let mut proto = s.http_version.to_string();
                    if combo_choice(
                        ui,
                        "protocol",
                        &mut proto,
                        &[("1", "http/1.1"), ("2", "http/2"), ("3", "http/3")],
                        190.0,
                        true,
                    ) {
                        if let Ok(v) = proto.parse::<u8>() {
                            s.http_version = v;
                        }
                    }
                    ui.end_row();

                    ui.label("ip mode");
                    combo_choice(
                        ui,
                        "ip-mode",
                        &mut s.ip_mode,
                        &[
                            ("dual_stack", "dual stack"),
                            ("prefer_ipv4", "prefer ipv4"),
                            ("prefer_ipv6", "prefer ipv6"),
                            ("ipv4_only", "ipv4 only"),
                            ("ipv6_only", "ipv6 only"),
                        ],
                        190.0,
                        true,
                    );
                    ui.end_row();

                    ui.label("mtu");
                    win95::number_field(ui, &mut s.mtu, 576..=9000, 90.0, true);
                    ui.end_row();

                    ui.label("local proxy port");
                    win95::number_field(ui, &mut s.socks_port, 1..=65535, 90.0, true);
                    ui.end_row();

                    ui.label("dns");
                    combo_choice(
                        ui,
                        "dns",
                        &mut s.dns_provider,
                        &[
                            ("system", "system"),
                            ("google", "google"),
                            ("cloudflare", "cloudflare"),
                            ("quad9", "quad9"),
                            ("custom", "custom doh"),
                        ],
                        190.0,
                        true,
                    );
                    ui.end_row();

                    if s.dns_provider == "custom" {
                        ui.label("custom doh");
                        win95::text_field(
                            ui,
                            &mut s.custom_doh,
                            230.0,
                            "https://example.com/dns-query",
                            false,
                            true,
                        );
                        ui.end_row();
                    }
                });
        });

        ui.add_space(6.0);

        win95::group_box(ui, "transport security", Some(Icon::Lock), |ui| {
            egui::Grid::new("w95-set-transport")
                .num_columns(2)
                .spacing([12.0, 7.0])
                .show(ui, |ui| {
                    let tls_enabled = s.http_version != 3;
                    ui.label("tls fingerprint");
                    ui.add_enabled_ui(tls_enabled, |ui| {
                        combo_choice(
                            ui,
                            "utls",
                            &mut s.utls,
                            &[
                                ("firefox", "firefox"),
                                ("chrome", "chrome"),
                                ("safari", "safari"),
                                ("ios", "ios"),
                                ("edge", "edge"),
                                ("randomized", "randomized"),
                            ],
                            170.0,
                            true,
                        );
                    });
                    ui.end_row();

                    ui.label("fragmentation");
                    ui.add_enabled_ui(tls_enabled, |ui| {
                        combo_choice(
                            ui,
                            "frag",
                            &mut s.tls_fragment,
                            &[
                                ("off", "off"),
                                ("record", "record"),
                                ("packet", "packet"),
                                ("combined", "combined"),
                            ],
                            170.0,
                            true,
                        );
                    });
                    ui.end_row();

                    if s.tls_fragment == "packet" || s.tls_fragment == "combined" {
                        ui.label("fragment delay (ms)");
                        win95::number_field(
                            ui,
                            &mut s.fragment_delay,
                            50..=2000,
                            90.0,
                            tls_enabled,
                        );
                        ui.end_row();
                    }

                    ui.label("http/2 streams");
                    win95::number_field(
                        ui,
                        &mut s.max_streams,
                        2..=128,
                        90.0,
                        s.http_version == 2,
                    );
                    ui.end_row();
                });
        });

        ui.add_space(6.0);

        win95::group_box(ui, "routing", Some(Icon::Server), |ui| {
            let mut tun = !s.proxy_only;
            if win95::checkbox(ui, &mut tun, "route all traffic through the vpn (tun mode)") {
                s.proxy_only = !tun;
            }
            ui.add_space(3.0);
            win95::checkbox(
                ui,
                &mut s.bypass_local,
                "bypass local networks (keep lan and loopback direct)",
            );
        });

        ui.add_space(6.0);

        win95::group_box(ui, "advanced", Some(Icon::Gear), |ui| {
            egui::Grid::new("w95-set-advanced")
                .num_columns(2)
                .spacing([12.0, 7.0])
                .show(ui, |ui| {
                    ui.label("custom edge");
                    win95::text_field(
                        ui,
                        &mut s.custom_edge,
                        230.0,
                        "optional hostname",
                        false,
                        true,
                    );
                    ui.end_row();

                    ui.label("custom sni");
                    win95::text_field(
                        ui,
                        &mut s.custom_sni,
                        230.0,
                        "optional server name",
                        false,
                        true,
                    );
                    ui.end_row();

                    ui.label("latency probe");
                    win95::text_field(
                        ui,
                        &mut s.latency_probe,
                        230.0,
                        "https://www.gstatic.com/generate_204",
                        false,
                        true,
                    );
                    ui.end_row();
                });
        });

        ui.add_space(6.0);

        win95::group_box(ui, "upstream proxy", Some(Icon::Computer), |ui| {
            win95::checkbox(
                ui,
                &mut s.upstream_enabled,
                "connect through another proxy",
            );
            ui.add_space(3.0);
            let upstream_enabled = s.upstream_enabled;
            ui.add_enabled_ui(upstream_enabled, |ui| {
                egui::Grid::new("w95-set-upstream")
                    .num_columns(2)
                    .spacing([12.0, 7.0])
                    .show(ui, |ui| {
                        ui.label("type");
                        combo_choice(
                            ui,
                            "upstream-type",
                            &mut s.upstream_type,
                            &[("socks5", "socks5"), ("http", "http")],
                            120.0,
                            true,
                        );
                        ui.end_row();

                        ui.label("host");
                        win95::text_field(ui, &mut s.upstream_host, 200.0, "", false, true);
                        ui.end_row();

                        ui.label("port");
                        win95::number_field(ui, &mut s.upstream_port, 1..=65535, 90.0, true);
                        ui.end_row();

                        ui.label("username");
                        win95::text_field(ui, &mut s.upstream_user, 200.0, "", false, true);
                        ui.end_row();

                        ui.label("password");
                        win95::text_field(ui, &mut s.upstream_pass, 200.0, "", true, true);
                        ui.end_row();
                    });
            });
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if win95::default_button(
                ui,
                "apply settings",
                Some(Icon::Gear),
                vec2(148.0, 28.0),
                true,
            ) {
                match core.update_settings(s.clone()) {
                    Ok(()) => settings_error.clear(),
                    Err(err) => *settings_error = err,
                }
            }
            if win95::button(
                ui,
                "reload",
                Some(Icon::Refresh),
                vec2(100.0, 28.0),
                true,
            ) {
                *s = core.snapshot().settings;
                settings_error.clear();
            }
        });

        if !settings_error.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                win95::draw_icon(ui.painter(), r, Icon::Info, true);
                ui.add_space(1.0);
                ui.add(
                    egui::Label::new(RichText::new(low(settings_error.as_str())).color(win95::RED))
                        .wrap(),
                );
            });
        }
        if !s.proxy_only {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                win95::draw_icon(ui.painter(), r, Icon::Info, true);
                ui.add_space(1.0);
                let tun_hint = if cfg!(windows) {
                    "tun mode needs administrator rights; the app will restart with a uac prompt."
                } else {
                    "tun mode needs root rights; start windows 95 vpn with sudo or turn on proxy-only mode."
                };
                ui.add(
                    egui::Label::new(RichText::new(tun_hint).small().color(win95::SHADOW)).wrap(),
                );
            });
        }
    }

    // ------------------------------------------------------------------
    // Log tab
    // ------------------------------------------------------------------

    fn log_tab(&mut self, ui: &mut egui::Ui, state: &crate::core::UiState) {
        win95::group_box(ui, "log", Some(Icon::Doc), |ui| {
            let frame = Frame::new()
                .fill(win95::WHITE)
                .inner_margin(Margin {
                    left: 4,
                    right: 4,
                    top: 4,
                    bottom: 4,
                });
            let inner = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .id_salt("w95-log-scroll")
                    .max_height(330.0)
                    .min_scrolled_height(140.0)
                    .auto_shrink([false, true])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if state.log.is_empty() {
                            ui.label(
                                RichText::new("(no log entries yet)")
                                    .font(win95::ui_font(12.0))
                                    .color(win95::SHADOW),
                            );
                        }
                        for line in &state.log {
                            ui.label(
                                RichText::new(low(line))
                                    .font(win95::mono_font(11.0))
                                    .color(win95::BLACK),
                            );
                        }
                    });
            });
            win95::bevel_edges(ui.painter(), inner.response.rect, false);
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            win95::draw_icon(ui.painter(), r, Icon::Computer, true);
            ui.add_space(1.0);
            ui.add(
                egui::Label::new(
                    RichText::new(low(format!("data directory: {}", state.data_dir)))
                        .small()
                        .color(win95::SHADOW),
                )
                .wrap(),
            );
        });
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for Win95VpnApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let quit = self.quitting || tray::quit_requested();
        if ctx.input(|i| i.viewport().close_requested()) {
            if quit {
                self.quitting = true;
            } else if self.tray.is_some() {
                // Keep running in the tray instead of exiting.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else {
                // No tray icon (Linux): closing the window quits the app.
                self.quitting = true;
            }
        }
        if tray::quit_requested() && !self.quitting {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        let state = self.core.snapshot();

        if let Some(tray) = &self.tray {
            #[cfg(windows)]
            if let Ok(handle) = frame.window_handle() {
                if let RawWindowHandle::Win32(win) = handle.as_raw() {
                    tray.attach_main(win.hwnd.get());
                }
            }
            #[cfg(not(windows))]
            let _ = frame;
            for event in tray.poll() {
                match event {
                    TrayEvent::Show => show_window(ctx),
                    TrayEvent::Toggle => {
                        if !state.active() {
                            if state.connected() {
                                self.core.disconnect();
                            } else {
                                self.core.connect();
                            }
                        }
                        show_window(ctx);
                    }
                    TrayEvent::Quit => {
                        self.quitting = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            let tip = tray_tooltip(&state);
            if tip != self.tray_status {
                self.tray_status = tip.clone();
                tray.update(&tip, state.connected(), state.active());
            }
        }

        // The Windows 95 look is always used, whatever the stored theme says.
        if state.settings.theme != self.applied_theme {
            win95::apply_style(ctx);
            self.applied_theme = state.settings.theme.clone();
        }

        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);

        // Custom title bar (the native window decorations are disabled).
        egui::TopBottomPanel::top("w95-titlebar")
            .exact_height(24.0)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(win95::NAVY))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                match win95::title_bar(
                    ui,
                    WINDOW_TITLE,
                    self.title_logo.id(),
                    focused,
                    maximized,
                ) {
                    win95::TitleAction::Minimize => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    win95::TitleAction::ToggleMaximize => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                    }
                    win95::TitleAction::Close => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    win95::TitleAction::None => {}
                }
            });

        // Status bar with sunken panes and the Win95 resize grip.
        egui::TopBottomPanel::bottom("w95-statusbar")
            .show_separator_line(false)
            .frame(
                Frame::NONE.fill(win95::FACE).inner_margin(Margin {
                    left: 4,
                    right: 2,
                    top: 2,
                    bottom: 2,
                }),
            )
            .show(ctx, |ui| {
                status_bar(ui, &state, maximized);
            });

        egui::CentralPanel::default()
            .frame(
                Frame::NONE.fill(win95::FACE).inner_margin(Margin {
                    left: 10,
                    right: 10,
                    top: 8,
                    bottom: 8,
                }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("w95-page-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if !state.signed_in || state.pending {
                            self.login_ui(ui, &state);
                        } else {
                            self.main_ui(ui, &state);
                        }
                        ui.add_space(2.0);
                    });
            });

        // Keep the hourglass animation ticking while a sign-in is in flight.
        if state.busy || state.browser_open || state.pending {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(tray) = &self.tray {
            tray.stop();
        }
        self.core.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

fn server_line(ui: &mut egui::Ui, text: &str) {
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
        win95::draw_icon(ui.painter(), r, Icon::Server, true);
        ui.add_space(1.0);
        ui.add(
            egui::Label::new(
                RichText::new(low(text))
                    .font(win95::mono_font(11.0))
                    .color(win95::BLACK),
            )
            .wrap(),
        );
    });
}

fn details_panel(ui: &mut egui::Ui, state: &crate::core::UiState) {
    let rows: [(&str, String); 4] = [
        (
            "latency",
            if state.latency_ms > 0 {
                format!("{} ms", state.latency_ms)
            } else {
                "measuring...".into()
            },
        ),
        (
            "exit",
            if state.exit_ip.is_empty() {
                "checking...".into()
            } else if state.exit_country.is_empty() {
                low(&state.exit_ip)
            } else {
                low(format!("{}  {}", state.exit_ip, state.exit_country))
            },
        ),
        (
            "traffic",
            format!(
                "\u{2193} {}  \u{2191} {}  ({} conns)",
                human_speed(state.traffic.down_speed),
                human_speed(state.traffic.up_speed),
                state.traffic.connections
            ),
        ),
        (
            "total",
            format!(
                "\u{2193} {}  \u{2191} {}",
                human_bytes(state.traffic.down_total),
                human_bytes(state.traffic.up_total)
            ),
        ),
    ];

    let frame = Frame::new()
        .fill(win95::WHITE)
        .inner_margin(Margin {
            left: 9,
            right: 9,
            top: 7,
            bottom: 7,
        });
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::Grid::new("w95-status-grid")
            .num_columns(2)
            .min_col_width(52.0)
            .spacing([12.0, 3.0])
            .show(ui, |ui| {
                for (name, value) in &rows {
                    ui.label(RichText::new(*name).color(win95::SHADOW));
                    ui.add(
                        egui::Label::new(RichText::new(value).color(win95::BLACK)).wrap(),
                    );
                    ui.end_row();
                }
            });
    });
    win95::bevel_edges(ui.painter(), inner.response.rect, false);
}

fn combo_choice(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut String,
    labels: &[(&str, &str)],
    width: f32,
    enabled: bool,
) -> bool {
    let selected_label = labels
        .iter()
        .find(|(v, _)| *v == value.as_str())
        .map(|(_, l)| *l)
        .unwrap_or(value.as_str());
    let options: Vec<(String, String)> = labels
        .iter()
        .map(|(v, l)| ((*v).to_owned(), (*l).to_owned()))
        .collect();
    if let Some(picked) = win95::combo(ui, id, value, selected_label, width, enabled, &options) {
        *value = picked;
        true
    } else {
        false
    }
}

fn tunnel_led(tunnel: &str) -> Color32 {
    match tunnel {
        "connected" => win95::GREEN,
        "connecting" | "disconnecting" => win95::YELLOW,
        "error" => win95::BRIGHT_RED,
        _ => win95::SHADOW,
    }
}

fn tunnel_label(tunnel: &str) -> &'static str {
    match tunnel {
        "connected" => "connected",
        "connecting" => "connecting...",
        "disconnecting" => "disconnecting...",
        "error" => "tunnel error",
        _ => "not connected",
    }
}

fn tunnel_text_color(tunnel: &str) -> Color32 {
    match tunnel {
        "connected" => win95::GREEN,
        "connecting" | "disconnecting" => win95::OLIVE,
        "error" => win95::RED,
        _ => win95::BLACK,
    }
}

fn status_bar(ui: &mut egui::Ui, state: &crate::core::UiState, maximized: bool) {
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.horizontal(|ui| {
        let avail = ui.available_width();
        let ver_w = 88.0;
        let grip_w = 18.0;
        let flex_w = (avail - ver_w - grip_w - 4.0).max(100.0);
        let h = 20.0;

        // Pane 1: connection state
        let r1 = win95::status_pane(ui, flex_w, h);
        let (led_color, text) = status_bar_state(state);
        {
            let p = ui.painter();
            win95::led(
                p,
                pos2((r1.left() + 11.0).round(), r1.center().y.round()),
                led_color,
            );
            p.with_clip_rect(r1.shrink2(vec2(4.0, 0.0))).text(
                pos2(r1.left() + 22.0, r1.center().y),
                Align2::LEFT_CENTER,
                text.as_str(),
                win95::ui_font(12.0),
                win95::BLACK,
            );
        }

        // Pane 2: version
        let r2 = win95::status_pane(ui, ver_w, h);
        ui.painter().text(
            pos2(r2.center().x, r2.center().y),
            Align2::CENTER_CENTER,
            format!("v{}", low(&state.version)),
            win95::ui_font(12.0),
            win95::BLACK,
        );

        // Resize grip (dragging it resizes the undecorated window)
        if win95::size_grip(ui, !maximized) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::BeginResize(
                    egui::ResizeDirection::SouthEast,
                ));
        }
    });
}

fn status_bar_state(state: &crate::core::UiState) -> (Color32, String) {
    if !state.signed_in || state.pending {
        if state.pending {
            (win95::YELLOW, "signing in...".to_string())
        } else if state.busy || state.browser_open {
            (win95::YELLOW, "waiting for sign-in...".to_string())
        } else {
            (win95::SHADOW, "not signed in".to_string())
        }
    } else {
        match state.tunnel.as_str() {
            "connected" => {
                if state.exit_country.is_empty() {
                    (win95::GREEN, "connected".to_string())
                } else {
                    (
                        win95::GREEN,
                        format!("connected - {}", low(&state.exit_country)),
                    )
                }
            }
            "connecting" => (win95::YELLOW, "connecting...".to_string()),
            "disconnecting" => (win95::YELLOW, "disconnecting...".to_string()),
            "error" => (win95::BRIGHT_RED, "tunnel error".to_string()),
            _ => (win95::SHADOW, "not connected".to_string()),
        }
    }
}

fn tray_tooltip(state: &crate::core::UiState) -> String {
    if state.connected() {
        if state.exit_country.is_empty() {
            "windows 95 vpn — connected".to_string()
        } else {
            format!("windows 95 vpn — connected ({})", low(&state.exit_country))
        }
    } else if state.tunnel == "connecting" {
        "windows 95 vpn — connecting…".to_string()
    } else if state.tunnel == "disconnecting" {
        "windows 95 vpn — disconnecting…".to_string()
    } else if state.tunnel == "error" {
        "windows 95 vpn — error".to_string()
    } else {
        "windows 95 vpn — disconnected".to_string()
    }
}

fn human_bytes(value: i64) -> String {
    let v = value.max(0) as f64;
    const UNITS: [&str; 4] = ["b", "kb", "mb", "gb"];
    let mut idx = 0;
    let mut size = v;
    while size >= 1024.0 && idx < UNITS.len() - 1 {
        size /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{}{}", size as i64, UNITS[idx])
    } else {
        format!("{:.1}{}", size, UNITS[idx])
    }
}

fn human_speed(value: i64) -> String {
    format!("{}/s", human_bytes(value))
}
