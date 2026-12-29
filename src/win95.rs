//! Windows 95 style primitives: classic palette, bevels, pixel icons and
//! custom-drawn widgets (buttons, checkboxes, combo boxes, tabs, title bar).
//!
//! Everything here is drawn manually with the egui painter so the controls get
//! the authentic two-pixel 3D bevels instead of modern flat/rounded styling.

use eframe::egui::{
    self, pos2, vec2, Align, Color32, FontFamily, FontId, Key, Layout, Margin, Painter,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Ui, UiBuilder, Vec2,
};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Classic Windows 95 palette
// ---------------------------------------------------------------------------

pub const FACE: Color32 = Color32::from_rgb(0xC0, 0xC0, 0xC0);
pub const LIGHT: Color32 = Color32::from_rgb(0xDF, 0xDF, 0xDF);
pub const HILITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const SHADOW: Color32 = Color32::from_rgb(0x80, 0x80, 0x80);
pub const BLACK: Color32 = Color32::from_rgb(0x00, 0x00, 0x00);
pub const WHITE: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const NAVY: Color32 = Color32::from_rgb(0x00, 0x00, 0x80);
pub const GREEN: Color32 = Color32::from_rgb(0x00, 0x80, 0x00);
pub const LIME: Color32 = Color32::from_rgb(0x00, 0xFF, 0x00);
pub const RED: Color32 = Color32::from_rgb(0x80, 0x00, 0x00);
pub const BRIGHT_RED: Color32 = Color32::from_rgb(0xFF, 0x00, 0x00);
pub const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xFF, 0x00);
pub const OLIVE: Color32 = Color32::from_rgb(0x80, 0x80, 0x00);
pub const TEAL: Color32 = Color32::from_rgb(0x00, 0x80, 0x80);
pub const BLUE: Color32 = Color32::from_rgb(0x00, 0x00, 0xFF);
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xCC);

pub const CTRL_H: f32 = 24.0;

// ---------------------------------------------------------------------------
// Fonts and style
// ---------------------------------------------------------------------------

pub fn bold_family() -> FontFamily {
    FontFamily::Name("w95_bold".into())
}

pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn windows_fonts_dir() -> std::path::PathBuf {
    let windir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    windir.join("Fonts")
}

/// Loads Microsoft Sans Serif (fallback Tahoma) as the UI font and Tahoma Bold
/// as the title-bar font. If the font files are missing the bundled egui fonts
/// are kept so the app still starts.
pub fn install_fonts(ctx: &egui::Context) {
    let dir = windows_fonts_dir();
    let regular = std::fs::read(dir.join("micross.ttf"))
        .or_else(|_| std::fs::read(dir.join("tahoma.ttf")))
        .ok();
    let bold = std::fs::read(dir.join("tahomabd.ttf")).ok();

    let mut fonts = egui::FontDefinitions::default();
    let mut proportional = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if let Some(bytes) = regular {
        fonts.font_data.insert(
            "w95_ui".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        proportional.insert(0, "w95_ui".to_owned());
        fonts
            .families
            .insert(FontFamily::Proportional, proportional.clone());
        if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
            if !mono.iter().any(|n| n == "w95_ui") {
                mono.push("w95_ui".to_owned());
            }
        }
    }

    if let Some(bytes) = bold {
        fonts.font_data.insert(
            "w95_bold".to_owned(),
            Arc::new(egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
                scale: 0.84,
                ..Default::default()
            })),
        );
        let mut family = vec!["w95_bold".to_owned()];
        for name in &proportional {
            if !family.contains(name) {
                family.push(name.clone());
            }
        }
        fonts.families.insert(bold_family(), family);
    } else {
        // No bold face available: fall back to the regular fonts.
        fonts.families.insert(bold_family(), proportional);
    }

    ctx.set_fonts(fonts);
}

/// Applies the Windows 95 classic colour scheme and metrics. Called at start
/// and whenever the app thinks about switching themes: the Win95 look is used
/// for both "dark" and "light" settings.
pub fn apply_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.dark_mode = false;
    v.override_text_color = None;
    v.panel_fill = FACE;
    v.window_fill = WHITE; // popup lists and tooltips are white in Win95
    v.window_stroke = Stroke::new(1.0_f32, SHADOW);
    v.window_corner_radius = egui::CornerRadius::ZERO;
    v.menu_corner_radius = egui::CornerRadius::ZERO;
    v.window_shadow = egui::Shadow::NONE;
    v.popup_shadow = egui::Shadow::NONE;
    v.extreme_bg_color = WHITE;
    v.faint_bg_color = FACE;
    v.code_bg_color = WHITE;
    v.selection.bg_fill = NAVY;
    v.selection.stroke = Stroke::new(1.0_f32, WHITE);
    v.hyperlink_color = NAVY;
    v.warn_fg_color = OLIVE;
    v.error_fg_color = RED;
    v.button_frame = true;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    v.striped = false;

    fn widget(w: &mut egui::style::WidgetVisuals, fill: Color32, fg: Color32, stroke: Color32) {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0_f32, stroke);
        w.fg_stroke = Stroke::new(1.0_f32, fg);
        w.corner_radius = egui::CornerRadius::ZERO;
        w.expansion = 0.0;
    }
    widget(&mut v.widgets.noninteractive, FACE, BLACK, SHADOW);
    widget(&mut v.widgets.inactive, FACE, BLACK, SHADOW);
    widget(&mut v.widgets.hovered, BUTTON_HOVER, BLACK, NAVY);
    widget(&mut v.widgets.active, Color32::from_rgb(0xA8, 0xA8, 0xA8), BLACK, SHADOW);
    widget(&mut v.widgets.open, FACE, BLACK, SHADOW);

    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 14.0;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 2.0;
    scroll.handle_min_length = 20.0;
    scroll.foreground_color = false;
    scroll.floating = false;

    // Hard, aliased edges keep the two-pixel bevels and pixel-art icons crisp,
    // exactly like the original 16-colour Windows 95 controls.
    ctx.tessellation_options_mut(|o| {
        o.feathering = false;
        o.round_rects_to_pixels = true;
        o.round_text_to_pixels = true;
    });

    ctx.set_theme(egui::ThemePreference::Light);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.visuals = v.clone();
            style.text_styles = [
                (egui::TextStyle::Small, ui_font(11.0)),
                (egui::TextStyle::Body, ui_font(13.0)),
                (egui::TextStyle::Button, ui_font(13.0)),
                (egui::TextStyle::Heading, bold_font(14.0)),
                (egui::TextStyle::Monospace, mono_font(12.0)),
            ]
            .into();
            let sp = &mut style.spacing;
            sp.item_spacing = vec2(6.0, 5.0);
            sp.button_padding = vec2(8.0, 3.0);
            sp.interact_size = vec2(64.0, CTRL_H);
            sp.combo_width = 120.0;
            sp.menu_margin = Margin::same(2);
            sp.window_margin = Margin::same(4);
            sp.scroll = scroll.clone();
        });
    }
}

// ---------------------------------------------------------------------------
// Low level painting helpers
// ---------------------------------------------------------------------------

#[inline]
fn strip(p: &Painter, x0: f32, y0: f32, x1: f32, y1: f32, color: Color32) {
    if x1 > x0 && y1 > y0 {
        p.rect_filled(Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)), 0.0, color);
    }
}

/// Draws only the two-pixel 3D bevel around `rect` (without touching the fill).
pub fn bevel_edges(p: &Painter, rect: Rect, raised: bool) {
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let (tl, br) = if raised { (HILITE, BLACK) } else { (BLACK, HILITE) };
    let (tl2, br2) = if raised { (LIGHT, SHADOW) } else { (SHADOW, LIGHT) };
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    // outer ring
    strip(p, l, t, r - 1.0, t + 1.0, tl);
    strip(p, l, t + 1.0, l + 1.0, b - 1.0, tl);
    strip(p, l + 1.0, b - 1.0, r, b, br);
    strip(p, r - 1.0, t + 1.0, r, b - 1.0, br);
    // inner ring
    let (l, t, r, b) = (l + 1.0, t + 1.0, r - 1.0, b - 1.0);
    strip(p, l, t, r - 1.0, t + 1.0, tl2);
    strip(p, l, t + 1.0, l + 1.0, b - 1.0, tl2);
    strip(p, l + 1.0, b - 1.0, r, b, br2);
    strip(p, r - 1.0, t + 1.0, r, b - 1.0, br2);
}

/// Fills `rect` and draws a bevel. Call this *before* drawing the contents.
pub fn bevel(p: &Painter, rect: Rect, raised: bool, fill: Color32) {
    p.rect_filled(rect, 0.0, fill);
    bevel_edges(p, rect, raised);
}

pub fn raised(p: &Painter, rect: Rect, fill: Color32) {
    bevel(p, rect, true, fill);
}

pub fn sunken(p: &Painter, rect: Rect, fill: Color32) {
    bevel(p, rect, false, fill);
}

/// Classic etched horizontal separator (dark line + white highlight).
pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 2.0), Sense::hover());
    let p = ui.painter();
    strip(p, rect.left(), rect.top(), rect.right(), rect.top() + 1.0, SHADOW);
    strip(p, rect.left(), rect.top() + 1.0, rect.right(), rect.top() + 2.0, WHITE);
}

fn dotted_rect(p: &Painter, rect: Rect, color: Color32) {
    let mut x = rect.left();
    while x < rect.right() - 0.5 {
        let x1 = (x + 1.0).min(rect.right());
        strip(p, x, rect.top(), x1, rect.top() + 1.0, color);
        strip(p, x, rect.bottom() - 1.0, x1, rect.bottom(), color);
        x += 2.0;
    }
    let mut y = rect.top();
    while y < rect.bottom() - 0.5 {
        let y1 = (y + 1.0).min(rect.bottom());
        strip(p, rect.left(), y, rect.left() + 1.0, y1, color);
        strip(p, rect.right() - 1.0, y, rect.right(), y1, color);
        y += 2.0;
    }
}

fn lighten(c: Color32) -> Color32 {
    Color32::from_rgb(
        c.r() + (255 - c.r()) / 2,
        c.g() + (255 - c.g()) / 2,
        c.b() + (255 - c.b()) / 2,
    )
}

/// A small Win95-style LED indicator.
pub fn led(p: &Painter, center: Pos2, color: Color32) {
    let r = Rect::from_center_size(center, vec2(11.0, 11.0));
    p.rect_filled(r, 0.0, Color32::from_rgb(0x40, 0x40, 0x40));
    let inner = r.shrink(1.5);
    p.rect_filled(inner, 0.0, color);
    p.rect_filled(
        Rect::from_min_size(inner.min + vec2(1.0, 1.0), vec2(2.0, 2.0)),
        0.0,
        lighten(color),
    );
}

// ---------------------------------------------------------------------------
// Pixel art icons (16x16 grids rendered with hard pixels)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Plug,
    Stop,
    Globe,
    Refresh,
    Gear,
    Doc,
    User,
    Key,
    Exit,
    HourglassA,
    HourglassB,
    Computer,
    Lock,
    Server,
    Info,
}

// The grids are kept in one table to make them easy to edit.
fn icon_rows_table(icon: Icon) -> &'static [&'static str; 16] {
    match icon {
        Icon::Plug => PLUG,
        Icon::Stop => STOP,
        Icon::Globe => GLOBE,
        Icon::Refresh => REFRESH,
        Icon::Gear => GEAR,
        Icon::Doc => DOC,
        Icon::User => USER,
        Icon::Key => KEY,
        Icon::Exit => EXIT,
        Icon::HourglassA => HOURGLASS_A,
        Icon::HourglassB => HOURGLASS_B,
        Icon::Computer => COMPUTER,
        Icon::Lock => LOCK,
        Icon::Server => SERVER,
        Icon::Info => INFO,
    }
}

const PLUG: &[&str; 16] = &[
    "................",
    "....k..k..k..k..",
    "....k..k..k..k..",
    "....k..k..k..k..",
    "...kkkkkkkkkkk..",
    "...kwwwwwwwwwk..",
    "...kwgggggggwk..",
    "...kwgEEEEggwk..",
    "...kwgEeeEggwk..",
    "...kwgEeeEggwk..",
    "...kwgEEEEggwk..",
    "...kwgggggggwk..",
    "...kwwwwwwwwwk..",
    "....kkkkkkkkk...",
    "......kkkk......",
    "................",
];

const STOP: &[&str; 16] = &[
    "................",
    ".....kkkkkk.....",
    "...kkrrrrrrkk...",
    "..krrrrrrrrrrk..",
    "..krrwwrrwwrrk..",
    ".krrrwwrrwwrrrk.",
    ".krrrrwwwwrrrrk.",
    ".krrrrrwwrrrrrk.",
    ".krrrrrwwrrrrrk.",
    ".krrrrwwwwrrrrk.",
    ".krrrwwrrwwrrrk.",
    "..krrwwrrwwrrk..",
    "..krrrrrrrrrrk..",
    "...kkrrrrrrkk...",
    ".....kkkkkk.....",
    "................",
];

const GLOBE: &[&str; 16] = &[
    "................",
    ".....kkkkkk.....",
    "...kkBBBBBBkk...",
    "..kBBBBBeeBBBk..",
    "..kBBBBeeeBBBk..",
    ".kBBBBBBeeBBBBk.",
    ".kBeBBBBBBBBBBk.",
    ".kBeeeBBBBBBBBk.",
    ".kBBBBeeeBBBBBk.",
    ".kBBBBBBeeBBBBk.",
    ".kBBBBBBBBBBBBk.",
    "..kBBBBBBBBBBk..",
    "..kBBBeeeBBBBk..",
    "...kkBBBBBBkk...",
    ".....kkkkkk.....",
    "................",
];

const REFRESH: &[&str; 16] = &[
    "................",
    ".....kkkkkk.....",
    "...kkeEEEeeek...",
    "..kee......kee..",
    "..ke.....kk.ek..",
    ".ke.....kEEk.k..",
    ".ke....kEEk.....",
    ".ke....kEk......",
    ".ke....kEk......",
    ".ke....kEk......",
    ".ke.....kk......",
    "..ke............",
    "..kee..........k",
    "...kkee......ek.",
    ".....kkeeeeek...",
    "................",
];

const GEAR: &[&str; 16] = &[
    "................",
    "......kkkk......",
    ".....kggggk.....",
    "..kkkggggggkkk..",
    ".kggggggkkggggk.",
    ".kgggggkkkkgggk.",
    "..kggggkllkggk..",
    "..kgggkllllkgk..",
    "..kgggkllllkgk..",
    "..kggggkllkggk..",
    ".kgggggkkkkgggk.",
    ".kggggggkkggggk.",
    "..kkkggggggkkk..",
    ".....kggggk.....",
    "......kkkk......",
    "................",
];

const DOC: &[&str; 16] = &[
    "................",
    "....kkkkkkkk....",
    "....kwwwwwwkk...",
    "....kwwwwwwkwk..",
    "....kwwwwwwkkkk.",
    "....kwwwwwwwwwk.",
    "....kwkkkkkkwwk.",
    "....kwwwwwwwwwk.",
    "....kwwwwwwwwwk.",
    "....kwkkkkkkwwk.",
    "....kwwwwwwwwwk.",
    "....kwwwwwwwwwk.",
    "....kwkkkkkkwwk.",
    "....kwwwwwwwwwk.",
    "....kkkkkkkkkkk.",
    "................",
];

const USER: &[&str; 16] = &[
    "................",
    "......kkkk......",
    ".....kssssk.....",
    "....kssssssk....",
    "....kssssssk....",
    "....kssssssk....",
    ".....kssssk.....",
    "......kkkk......",
    "....kkBBBBkk....",
    "...kBBBBBBBBk...",
    "..kBBBBBBBBBBk..",
    "..kBBBBBBBBBBk..",
    ".kBBBBBBBBBBBBk.",
    ".kBBBBBBBBBBBBk.",
    ".kBBBBBBBBBBBBk.",
    "................",
];

const KEY: &[&str; 16] = &[
    "................",
    "....kkkkk.......",
    "...kyyyyyk......",
    "..kyykkkyyk.....",
    "..kyk...kyk.....",
    "..kyykkkyyk.....",
    "...kyyyyyk......",
    "....kyyyk.......",
    ".....kyyk.......",
    ".....kyyk.......",
    ".....kyyyk......",
    ".....kyyk.......",
    ".....kyyyk......",
    ".....kyyk.......",
    ".....kyk........",
    "................",
];

const EXIT: &[&str; 16] = &[
    "................",
    "..kkkkkkkkk.....",
    "..kwwwwwwwk.....",
    "..kwwwwwwwk..k..",
    "..kwwwwwwwk..kk.",
    "..kwwwwwwwk.kek.",
    "..kwwwwwwwkkeeek",
    "..kwwwwwwwkkeeek",
    "..kwwwwwwwk.kek.",
    "..kwwwwwwwk..kk.",
    "..kwwwwwwwk..k..",
    "..kwwwwwwwk.....",
    "..kwwwwwwwk.....",
    "..kkkkkkkkk.....",
    "................",
    "................",
];

const HOURGLASS_A: &[&str; 16] = &[
    "................",
    "...kkkkkkkkkk...",
    "...kwwwwwwwwk...",
    "...kyyyyyyyyk...",
    "...kwyyyyyywk...",
    "....kwyyyywk....",
    ".....kwyywk.....",
    "......kwwk......",
    "......kwwk......",
    ".....kw..wk.....",
    "....kw....wk....",
    "...kw......wk...",
    "...kwwwwwwwwk...",
    "...kwwwwwwwwk...",
    "...kkkkkkkkkk...",
    "................",
];

const HOURGLASS_B: &[&str; 16] = &[
    "................",
    "...kkkkkkkkkk...",
    "...kwwwwwwwwk...",
    "...kwyyyyyywk...",
    "...kwwyyyywwk...",
    "....kwwyywwk....",
    ".....kwwwwk.....",
    "......kwwk......",
    "......kwwk......",
    ".....kwyywk.....",
    "....kwyyyywk....",
    "...kwyyyyyywk...",
    "...kwwwwwwwwk...",
    "...kwwwwwwwwk...",
    "...kkkkkkkkkk...",
    "................",
];

const COMPUTER: &[&str; 16] = &[
    "................",
    ".kkkkkkkkkkkkkk.",
    ".kwwwwwwwwwwwwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwBBBBBBBBBBwk.",
    ".kwwwwwwwwwwwwk.",
    ".kkkkkkkkkkkkkk.",
    "......kggk......",
    ".....kggggk.....",
    "...kkggggggkk...",
    "..kggggggggggk..",
    "................",
];

const LOCK: &[&str; 16] = &[
    "................",
    ".....kkkkkk.....",
    "....kggggggk....",
    "....kgkkkkgk....",
    "....kgk..kgk....",
    "....kgk..kgk....",
    "...kkkkkkkkkk...",
    "...kyyyyyyyyk...",
    "...kyyyyyyyyk...",
    "...kyyykkyyyk...",
    "...kyyykkyyyk...",
    "...kyyyyyyyyk...",
    "...kyyyyyyyyk...",
    "...kkkkkkkkkk...",
    "................",
    "................",
];

const SERVER: &[&str; 16] = &[
    "................",
    "..kkkkkkkkkkkk..",
    "..kggggggggggk..",
    "..kgEekkkkgggk..",
    "..kggggggggggk..",
    "..kggggggggggk..",
    "..kkkkkkkkkkkk..",
    "..kggggggggggk..",
    "..kgEekkkkgggk..",
    "..kggggggggggk..",
    "..kggggggggggk..",
    "..kkkkkkkkkkkk..",
    "..kggggggggggk..",
    "..kgEekkkkgggk..",
    "..kkkkkkkkkkkk..",
    "................",
];

const INFO: &[&str; 16] = &[
    "................",
    ".....kkkkkk.....",
    "...kkBBBBBBkk...",
    "..kBBBBwwBBBBk..",
    "..kBBBBwwBBBBk..",
    ".kBBBBBBBBBBBBk.",
    ".kBBBBBBBBBBBBk.",
    ".kBBBBBwwBBBBBk.",
    ".kBBBBBwwBBBBBk.",
    ".kBBBBBwwBBBBBk.",
    ".kBBBBBwwBBBBBk.",
    "..kBBBBwwBBBBk..",
    "..kBBBBBBBBBBk..",
    "...kkBBBBBBkk...",
    ".....kkkkkk.....",
    "................",
];

fn palette(ch: char) -> Option<Color32> {
    Some(match ch {
        'k' => Color32::from_rgb(0x00, 0x00, 0x00),
        'w' => Color32::from_rgb(0xFF, 0xFF, 0xFF),
        'l' => Color32::from_rgb(0xDF, 0xDF, 0xDF),
        'g' => Color32::from_rgb(0xC0, 0xC0, 0xC0),
        'd' => Color32::from_rgb(0x80, 0x80, 0x80),
        'o' => Color32::from_rgb(0xFF, 0x80, 0x00),
        'O' => Color32::from_rgb(0xC0, 0x60, 0x00),
        'y' => Color32::from_rgb(0xFF, 0xFF, 0x00),
        'Y' => Color32::from_rgb(0x80, 0x80, 0x00),
        'e' => Color32::from_rgb(0x00, 0x80, 0x00),
        'E' => Color32::from_rgb(0x00, 0xFF, 0x00),
        't' => Color32::from_rgb(0x00, 0x80, 0x80),
        'n' => Color32::from_rgb(0x00, 0x00, 0x80),
        'B' => Color32::from_rgb(0x00, 0x00, 0xFF),
        'r' => Color32::from_rgb(0xC0, 0x00, 0x00),
        'R' => Color32::from_rgb(0xFF, 0x00, 0x00),
        'm' => Color32::from_rgb(0x80, 0x00, 0x00),
        'c' => Color32::from_rgb(0x00, 0xFF, 0xFF),
        'p' => Color32::from_rgb(0x80, 0x00, 0x80),
        'j' => Color32::from_rgb(0x80, 0x40, 0x00),
        's' => Color32::from_rgb(0xFF, 0xE0, 0xC0),
        _ => return None,
    })
}

fn disabled_color(c: Color32) -> Color32 {
    // Turn the colour into an etched gray for disabled buttons.
    let lum = (c.r() as u32 * 3 + c.g() as u32 * 6 + c.b() as u32) / 10;
    let v = if lum > 160 { 0xB0 } else { 0x90 } as u8;
    Color32::from_rgb(v, v, v)
}

/// Draws a 16x16 pixel icon scaled to `rect` (kept square).
pub fn draw_icon(p: &Painter, rect: Rect, icon: Icon, enabled: bool) {
    let rows = icon_rows_table(icon);
    let size = rect.width().min(rect.height());
    let pixel = size / 16.0;
    if pixel <= 0.0 {
        return;
    }
    let x0 = rect.left() + (rect.width() - size) * 0.5;
    let y0 = rect.top() + (rect.height() - size) * 0.5;
    for (iy, row) in rows.iter().enumerate() {
        let bytes = row.as_bytes();
        let mut ix = 0usize;
        while ix < 16 && ix < bytes.len() {
            let Some(color) = palette(bytes[ix] as char) else {
                ix += 1;
                continue;
            };
            // merge horizontal runs of the same colour
            let mut run = 1usize;
            while ix + run < 16
                && ix + run < bytes.len()
                && bytes[ix + run] == bytes[ix]
            {
                run += 1;
            }
            let c = if enabled { color } else { disabled_color(color) };
            let r = Rect::from_min_max(
                pos2(x0 + ix as f32 * pixel, y0 + iy as f32 * pixel),
                pos2(x0 + (ix + run) as f32 * pixel, y0 + (iy + 1) as f32 * pixel),
            );
            p.rect_filled(r, 0.0, c);
            ix += run;
        }
    }
}

/// Draws the classic 7x4 drop-down arrow centred on `center`.
pub fn drop_arrow(p: &Painter, center: Pos2, enabled: bool) {
    let color = if enabled { BLACK } else { SHADOW };
    let widths = [7.0f32, 5.0, 3.0, 1.0];
    let top = (center.y - 2.0).round();
    let cx = center.x.round();
    for (row, w) in widths.iter().enumerate() {
        let x0 = cx - (w / 2.0);
        strip(p, x0, top + row as f32, x0 + w, top + row as f32 + 1.0, color);
    }
}

fn draw_check(p: &Painter, box_rect: Rect, enabled: bool) {
    let color = if enabled { BLACK } else { SHADOW };
    let ox = box_rect.left();
    let oy = box_rect.top();
    // 13x13 box, chunky 2px check mark
    let pixels = [
        (2.0, 6.0),
        (3.0, 6.0),
        (3.0, 7.0),
        (4.0, 7.0),
        (4.0, 8.0),
        (5.0, 8.0),
        (5.0, 9.0),
        (6.0, 8.0),
        (6.0, 9.0),
        (7.0, 7.0),
        (7.0, 8.0),
        (8.0, 6.0),
        (8.0, 7.0),
        (9.0, 5.0),
        (9.0, 6.0),
        (10.0, 4.0),
        (10.0, 5.0),
    ];
    for (x, y) in pixels {
        p.rect_filled(
            Rect::from_min_size(pos2(ox + x, oy + y), vec2(1.0, 1.0)),
            0.0,
            color,
        );
    }
}

// ---------------------------------------------------------------------------
// Custom widgets
// ---------------------------------------------------------------------------

fn short_galley(p: &Painter, text: &str, font: FontId, color: Color32) -> Arc<egui::Galley> {
    p.layout_no_wrap(text.to_owned(), font, color)
}

/// Classic push button. Returns `true` when clicked.
pub fn button(ui: &mut Ui, text: &str, icon: Option<Icon>, size: Vec2, enabled: bool) -> bool {
    button_ex(ui, text, icon, size, enabled, false)
}

/// Default push button: same as [`button`] with the extra black outer frame.
pub fn default_button(ui: &mut Ui, text: &str, icon: Option<Icon>, size: Vec2, enabled: bool) -> bool {
    button_ex(ui, text, icon, size, enabled, true)
}

fn button_ex(
    ui: &mut Ui,
    text: &str,
    icon: Option<Icon>,
    size: Vec2,
    enabled: bool,
    is_default: bool,
) -> bool {
    let enabled = enabled && ui.is_enabled();
    let width = if size.x <= 0.0 {
        ui.available_width()
    } else {
        size.x
    };
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, size.y),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let pressed = enabled && resp.is_pointer_button_down_on();
    let hovered = enabled && resp.hovered();

    let body = if is_default { rect.shrink(1.0) } else { rect };
    {
        let p = ui.painter();
        if is_default && enabled {
            p.rect_filled(rect, 0.0, BLACK);
            // Clip the four corner pixels of the outer frame (classic rounded
            // one-pixel corners of a Win95 default button).
            for (cx, cy) in [
                (rect.left(), rect.top()),
                (rect.right() - 1.0, rect.top()),
                (rect.left(), rect.bottom() - 1.0),
                (rect.right() - 1.0, rect.bottom() - 1.0),
            ] {
                p.rect_filled(Rect::from_min_size(pos2(cx, cy), vec2(1.0, 1.0)), 0.0, FACE);
            }
        }
        let fill = if hovered && !pressed { BUTTON_HOVER } else { FACE };
        bevel(p, body, !pressed, fill);

        let off = if pressed { vec2(1.0, 1.0) } else { Vec2::ZERO };
        let color = if enabled { BLACK } else { SHADOW };
        let font = ui_font(13.0);
        let galley = short_galley(p, text, font, color);
        let icon_w = if icon.is_some() { 16.0 + 5.0 } else { 0.0 };
        let total_w = icon_w + galley.size().x;
        let start_x = body.center().x - total_w / 2.0 + off.x;
        let cy = body.center().y + off.y;
        if let Some(ic) = icon {
            let r = Rect::from_min_size(
                pos2((start_x + off.x * 0.0).round(), (cy - 8.0).round()),
                vec2(16.0, 16.0),
            );
            draw_icon(p, r, ic, enabled);
        }
        let text_x = (start_x + icon_w).round();
        let text_y = (cy - galley.size().y / 2.0).round();
        if !enabled {
            p.galley(pos2(text_x + 1.0, text_y + 1.0), galley.clone(), WHITE);
        }
        p.galley(pos2(text_x, text_y), galley, color);
        if resp.has_focus() {
            dotted_rect(p, body.shrink(3.0), BLACK);
        }
    }
    if enabled && resp.clicked() {
        resp.request_focus();
    }
    resp.clicked()
        || (enabled
            && resp.has_focus()
            && ui.input(|i| i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)))
}

/// Classic check box with label. Returns `true` when the value changed.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, text: &str) -> bool {
    let enabled = ui.is_enabled();
    let width = ui.available_width().max(32.0);
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, 20.0),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let clicked = resp.clicked()
        || (enabled
            && resp.has_focus()
            && ui.input(|i| i.key_pressed(Key::Space)));
    if enabled && clicked {
        *checked = !*checked;
        resp.request_focus();
    }
    let p = ui.painter();
    let box_rect = Rect::from_min_size(
        pos2(rect.left().round(), (rect.center().y - 6.5).round()),
        vec2(13.0, 13.0),
    );
    bevel(p, box_rect, false, if enabled { WHITE } else { FACE });
    if *checked {
        draw_check(p, box_rect, enabled);
    }
    let color = if enabled { BLACK } else { SHADOW };
    let galley = short_galley(p, text, ui_font(13.0), color);
    let text_x = (box_rect.right() + 6.0).round();
    let text_y = (rect.center().y - galley.size().y / 2.0).round();
    if !enabled {
        p.galley(pos2(text_x + 1.0, text_y + 1.0), galley.clone(), WHITE);
    }
    p.galley(pos2(text_x, text_y), galley, color);
    if resp.has_focus() {
        dotted_rect(p, rect.shrink(1.0), BLACK);
    }
    enabled && clicked
}

/// Fixed-width label cell used to align form rows.
pub fn label_cell(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, CTRL_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.label(text);
        },
    );
}

/// Single-line white sunken text field. Returns `true` when edited.
pub fn text_field(
    ui: &mut Ui,
    value: &mut String,
    width: f32,
    hint: &str,
    password: bool,
    enabled: bool,
) -> bool {
    let enabled = enabled && ui.is_enabled();
    let width = if width <= 0.0 {
        ui.available_width()
    } else {
        width
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, CTRL_H), Sense::hover());
    bevel(
        ui.painter(),
        rect,
        false,
        if enabled { WHITE } else { FACE },
    );
    let inner = rect.shrink(2.0);
    let mut changed = false;
    let font = ui_font(13.0);
    let hint_color = SHADOW;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if !enabled { ui.disable(); }
            let edit = egui::TextEdit::singleline(value)
                .frame(false)
                .margin(Margin::symmetric(3, 2))
                .vertical_align(Align::Center)
                .desired_width(inner.width() - 6.0)
                .font(font)
                .text_color(if enabled { BLACK } else { SHADOW })
                .hint_text(egui::RichText::new(hint).color(hint_color).font(ui_font(12.0)))
                .password(password);
            let resp = ui.add_sized(inner.size(), edit);
            changed = resp.changed();
        },
    );
    changed
}

/// White sunken numeric field with Win95 styling. Drag to adjust or click to
/// type a value. Returns `true` when the value changed.
pub fn number_field<T: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    width: f32,
    enabled: bool,
) -> bool {
    let enabled = enabled && ui.is_enabled();
    let width = if width <= 0.0 {
        ui.available_width()
    } else {
        width
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, CTRL_H), Sense::hover());
    bevel(
        ui.painter(),
        rect,
        false,
        if enabled { WHITE } else { FACE },
    );
    let inner = rect.shrink(2.0);
    let mut changed = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            if !enabled { ui.disable(); }
            {
                let v = ui.visuals_mut();
                v.extreme_bg_color = WHITE;
                // Make the DragValue's internal button blend into our field.
                for w in [
                    &mut v.widgets.inactive,
                    &mut v.widgets.hovered,
                    &mut v.widgets.active,
                    &mut v.widgets.open,
                ] {
                    w.bg_fill = Color32::TRANSPARENT;
                    w.weak_bg_fill = Color32::TRANSPARENT;
                    w.bg_stroke = Stroke::NONE;
                    w.expansion = 0.0;
                }
                v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, BLACK);
            }
            ui.spacing_mut().button_padding = vec2(4.0, 1.0);
            ui.spacing_mut().interact_size = vec2(inner.width(), inner.height());
            let resp = ui.add_sized(
                inner.size(),
                egui::DragValue::new(value)
                    .range(range)
                    .speed(1.0)
                    .max_decimals(0),
            );
            changed = resp.changed();
        },
    );
    changed
}

/// Classic Win95 combo box. Returns `Some(value)` when another option was
/// picked from the drop-down list.
pub fn combo(
    ui: &mut Ui,
    id_salt: &str,
    selected_value: &str,
    selected_text: &str,
    width: f32,
    enabled: bool,
    options: &[(String, String)],
) -> Option<String> {
    let enabled = enabled && ui.is_enabled();
    let width = if width <= 0.0 {
        ui.available_width()
    } else {
        width
    };
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, CTRL_H),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let popup_id = ui.make_persistent_id(("w95-combo", id_salt));
    if enabled && resp.clicked() {
        resp.request_focus();
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }
    let mut chosen: Option<String> = None;
    {
        let p = ui.painter();
        bevel(p, rect, false, if enabled { WHITE } else { FACE });
        let arrow_rect = Rect::from_min_max(
            pos2(rect.right() - 20.0, rect.top() + 2.0),
            pos2(rect.right() - 2.0, rect.bottom() - 2.0),
        );
        let arrow_pressed = enabled && resp.is_pointer_button_down_on();
        bevel(p, arrow_rect, !arrow_pressed, if enabled { FACE } else { FACE });
        drop_arrow(p, arrow_rect.center(), enabled);

        let text_color = if enabled { BLACK } else { SHADOW };
        let font = ui_font(13.0);
        let galley = short_galley(p, selected_text, font, text_color);
        let clip = Rect::from_min_max(
            pos2(rect.left() + 4.0, rect.top() + 2.0),
            pos2(arrow_rect.left() - 2.0, rect.bottom() - 2.0),
        );
        if !enabled {
            p.with_clip_rect(clip).galley(
                pos2((clip.left() + 1.0).round(), (clip.center().y - galley.size().y / 2.0).round() + 1.0),
                galley.clone(),
                WHITE,
            );
        }
        p.with_clip_rect(clip).galley(
            pos2(clip.left().round(), (clip.center().y - galley.size().y / 2.0).round()),
            galley,
            text_color,
        );
        if resp.has_focus() {
            dotted_rect(p, rect.shrink(3.0), BLACK);
        }
    }

    if enabled {
        let result = egui::popup_below_widget(
            ui,
            popup_id,
            &resp,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                let row_h = 20.0;
                let mut picked: Option<String> = None;
                egui::ScrollArea::vertical()
                    .id_salt(("w95-combo-list", id_salt))
                    .max_height(248.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let row_w = ui.available_width();
                        for (value, label) in options {
                            let (row_rect, row_resp) =
                                ui.allocate_exact_size(vec2(row_w, row_h), Sense::click());
                            let selected = value == selected_value;
                            let highlight = selected || row_resp.hovered();
                            let text_color;
                            if highlight {
                                ui.painter().rect_filled(row_rect, 0.0, NAVY);
                                text_color = WHITE;
                            } else {
                                text_color = BLACK;
                            }
                            let font = ui_font(13.0);
                            let galley = ui
                                .painter()
                                .layout_no_wrap(label.clone(), font, text_color);
                            ui.painter().galley(
                                pos2(
                                    row_rect.left() + 5.0,
                                    (row_rect.center().y - galley.size().y / 2.0).round(),
                                ),
                                galley,
                                text_color,
                            );
                            if row_resp.clicked() && !selected {
                                picked = Some(value.clone());
                            }
                        }
                    });
                picked
            },
        );
        chosen = result.flatten();
    }
    chosen
}

// ---------------------------------------------------------------------------
// Group box, page panel and tabs
// ---------------------------------------------------------------------------

/// Draws the Win95 group box: an etched rectangle with the title interrupting
/// the top border.
pub fn group_box<R>(
    ui: &mut Ui,
    title: &str,
    icon: Option<Icon>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let frame = egui::Frame::new()
        .fill(Color32::TRANSPARENT)
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 16,
            bottom: 10,
        });
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
    let rect = inner.response.rect;
    let line_top = (rect.top() + 7.0).round();
    let border = Rect::from_min_max(pos2(rect.left().round(), line_top), pos2(rect.right().round(), rect.bottom().round()));
    let p = ui.painter();
    // Etched frame: gray outer line, white inner line.
    p.rect_stroke(border, 0.0, Stroke::new(1.0_f32, SHADOW), StrokeKind::Inside);
    if border.width() > 4.0 && border.height() > 4.0 {
        p.rect_stroke(
            border.shrink(1.0),
            0.0,
            Stroke::new(1.0_f32, WHITE),
            StrokeKind::Inside,
        );
    }

    // Title plaque over the top border.
    let font = ui_font(13.0);
    let galley = short_galley(p, title, font, BLACK);
    let icon_w = if icon.is_some() { 16.0 + 4.0 } else { 0.0 };
    let title_w = icon_w + galley.size().x;
    let title_left = border.left() + 8.0;
    let patch = Rect::from_min_size(pos2(title_left - 3.0, border.top() - 8.0), vec2(title_w + 6.0, 16.0));
    p.rect_filled(patch, 0.0, FACE);
    if let Some(ic) = icon {
        draw_icon(
            p,
            Rect::from_min_size(pos2(title_left, border.top() - 8.0), vec2(16.0, 16.0)),
            ic,
            true,
        );
    }
    p.galley(
        pos2(title_left + icon_w, border.top() - galley.size().y / 2.0),
        galley,
        BLACK,
    );
    inner.inner
}

/// Raised Win95 property page panel without tabs.
pub fn page<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .fill(FACE)
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 14,
            bottom: 12,
        });
    let avail = ui.available_width();
    let inner = frame.show(ui, |ui| {
        ui.set_width(avail - 24.0);
        add(ui)
    });
    bevel_edges(ui.painter(), inner.response.rect, true);
    inner.inner
}

/// Draws a Win95 tab strip with three tabs. Call [`end_tabs`] after rendering
/// the page panel so the selected tab can overlap the page border.
pub fn begin_tabs(ui: &mut Ui, selected: &mut usize, labels: &[&str; 3]) -> TabStrip {
    let avail = ui.available_width();
    let (strip, _) = ui.allocate_exact_size(vec2(avail, 24.0), Sense::hover());
    let strip_top = strip.top();
    let page_top = (strip_top + 24.0).round();
    let font = ui_font(13.0);
    let mut rects = [Rect::NOTHING; 3];
    let mut x = strip.left() + 1.0;
    for (i, label) in labels.iter().enumerate() {
        let galley = ui
            .painter()
            .layout_no_wrap((*label).to_owned(), font.clone(), BLACK);
        let w = (galley.size().x + 24.0).max(76.0).round();
        rects[i] = if i == *selected {
            // The selected tab is taller and later overlaps the page border.
            Rect::from_min_max(pos2(x, strip_top), pos2(x + w, page_top + 2.0))
        } else {
            Rect::from_min_max(pos2(x, strip_top + 3.0), pos2(x + w, page_top))
        };
        x += w;
    }

    let mut clicked_tab = None;
    // unselected first
    for (i, label) in labels.iter().enumerate() {
        if i == *selected {
            continue;
        }
        draw_tab(ui.painter(), rects[i], label, false);
    }
    // selected on top
    draw_selected_tab(ui.painter(), rects[*selected], labels[*selected]);

    for (i, r) in rects.iter().enumerate() {
        let resp = ui.interact(*r, ui.id().with(("w95-tab", i)), Sense::click());
        if resp.clicked() && i != *selected {
            clicked_tab = Some(i);
        }
    }
    if let Some(i) = clicked_tab {
        *selected = i;
    }
    TabStrip {
        selected_rect: rects[*selected],
        page_top,
    }
}

pub struct TabStrip {
    selected_rect: Rect,
    page_top: f32,
}

fn draw_tab(p: &Painter, rect: Rect, label: &str, _selected: bool) {
    bevel(p, rect, true, FACE);
    let galley = short_galley(p, label, ui_font(13.0), BLACK);
    p.galley(
        pos2(
            (rect.center().x - galley.size().x / 2.0).round(),
            (rect.center().y - galley.size().y / 2.0).round(),
        ),
        galley,
        BLACK,
    );
}

fn draw_selected_tab(p: &Painter, rect: Rect, label: &str) {
    // face fill with bevel on top / left / right, open at the bottom
    p.rect_filled(rect, 0.0, FACE);
    let (l, t, r, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    // outer: white top/left, black right
    strip(p, l, t, r - 1.0, t + 1.0, HILITE);
    strip(p, l, t + 1.0, l + 1.0, b, HILITE);
    strip(p, r - 1.0, t + 1.0, r, b, BLACK);
    // inner: light top/left, shadow right
    strip(p, l + 1.0, t + 1.0, r - 2.0, t + 2.0, LIGHT);
    strip(p, l + 1.0, t + 2.0, l + 2.0, b, LIGHT);
    strip(p, r - 2.0, t + 2.0, r - 1.0, b, SHADOW);
    let galley = short_galley(p, label, ui_font(13.0), BLACK);
    p.galley(
        pos2(
            (rect.center().x - galley.size().x / 2.0).round(),
            (rect.center().y - galley.size().y / 2.0 + 1.0).round(),
        ),
        galley,
        BLACK,
    );
}

/// Restores the selected tab's overlap over the page panel top border.
pub fn end_tabs(ui: &Ui, strip: &TabStrip) {
    let r = strip.selected_rect;
    let top = strip.page_top;
    let p = ui.painter();
    // interior over the page border (top..top+2)
    strip_rect(p, r.left() + 2.0, top, r.right() - 2.0, top + 2.0, FACE);
    // left border columns
    strip_rect(p, r.left(), top, r.left() + 1.0, top + 2.0, HILITE);
    strip_rect(p, r.left() + 1.0, top, r.left() + 2.0, top + 2.0, LIGHT);
    // right border columns
    strip_rect(p, r.right() - 2.0, top, r.right() - 1.0, top + 2.0, SHADOW);
    strip_rect(p, r.right() - 1.0, top, r.right(), top + 2.0, BLACK);
}

fn strip_rect(p: &Painter, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
    strip(p, x0, y0, x1, y1, c);
}

// ---------------------------------------------------------------------------
// Title bar, busy indicator and size grip
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TitleAction {
    None,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptionGlyph {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn caption_button(p: &Painter, rect: Rect, pressed: bool, hovered: bool, glyph: CaptionGlyph) {
    let fill = if hovered && !pressed { BUTTON_HOVER } else { FACE };
    bevel(p, rect, !pressed, fill);
    let off = if pressed { 1.0 } else { 0.0 };
    let cx = rect.center().x + off;
    let cy = rect.center().y + off;
    match glyph {
        CaptionGlyph::Minimize => {
            // small bar near the bottom-left of the glyph area
            strip(p, cx - 4.0, cy + 3.0, cx + 3.0, cy + 5.0, BLACK);
        }
        CaptionGlyph::Maximize => {
            let r = Rect::from_min_max(pos2(cx - 5.0, cy - 4.5), pos2(cx + 4.0, cy + 4.5));
            p.rect_filled(r, 0.0, BLACK);
            let inner = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + 2.0), pos2(r.right() - 1.0, r.bottom() - 1.0));
            p.rect_filled(inner, 0.0, FACE);
        }
        CaptionGlyph::Restore => {
            // back window (top-right)
            let back = Rect::from_min_max(pos2(cx - 2.5, cy - 5.0), pos2(cx + 5.0, cy + 2.5));
            p.rect_filled(back, 0.0, BLACK);
            p.rect_filled(
                Rect::from_min_max(pos2(back.left() + 1.0, back.top() + 2.0), pos2(back.right() - 1.0, back.bottom() - 1.0)),
                0.0,
                FACE,
            );
            // front window (bottom-left)
            let front = Rect::from_min_max(pos2(cx - 5.0, cy - 2.0), pos2(cx + 2.5, cy + 5.0));
            p.rect_filled(front.expand(1.0), 0.0, FACE);
            p.rect_filled(front, 0.0, BLACK);
            p.rect_filled(
                Rect::from_min_max(pos2(front.left() + 1.0, front.top() + 2.0), pos2(front.right() - 1.0, front.bottom() - 1.0)),
                0.0,
                FACE,
            );
        }
        CaptionGlyph::Close => {
            // 8x7 pixel X
            let pattern = [
                "xx....xx",
                ".xx..xx.",
                "..xxxx..",
                "...xx...",
                "..xxxx..",
                ".xx..xx.",
                "xx....xx",
            ];
            let x0 = (cx - 4.0).round();
            let y0 = (cy - 3.5).round();
            for (row, line) in pattern.iter().enumerate() {
                for (col, ch) in line.bytes().enumerate() {
                    if ch == b'x' {
                        p.rect_filled(
                            Rect::from_min_size(pos2(x0 + col as f32, y0 + row as f32), vec2(1.0, 1.0)),
                            0.0,
                            BLACK,
                        );
                    }
                }
            }
        }
    }
}

/// Paints the custom Win95 title bar. The window should be created without
/// native decorations so this becomes the real caption bar.
pub fn title_bar(
    ui: &mut Ui,
    title: &str,
    logo: TextureId,
    active: bool,
    maximized: bool,
) -> TitleAction {
    let avail = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(avail, 24.0), Sense::click_and_drag());
    let p = ui.painter();
    let bg = if active { NAVY } else { SHADOW };
    p.rect_filled(rect, 0.0, bg);

    // Windows 95 logo (22x18 bitmap from the bundled SVG artwork).
    let icon_rect = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 3.0), vec2(22.0, 18.0));
    p.image(
        logo,
        icon_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );

    let title_color = if active { WHITE } else { LIGHT };
    let galley = short_galley(p, title, bold_font(13.0), title_color);
    p.galley(
        pos2(rect.left() + 31.0, (rect.center().y - galley.size().y / 2.0).round()),
        galley,
        title_color,
    );

    // Caption buttons: minimize, maximize/restore, close.
    let bw: f32 = 18.0;
    let bh: f32 = 16.0;
    let gap = 2.0;
    let by = rect.top() + ((24.0 - bh) * 0.5).round();
    let close_x = rect.right() - 3.0 - bw;
    let max_x = close_x - gap - bw;
    let min_x = max_x - gap - bw;
    let r_min = Rect::from_min_size(pos2(min_x.round(), by), vec2(bw, bh));
    let r_max = Rect::from_min_size(pos2(max_x.round(), by), vec2(bw, bh));
    let r_close = Rect::from_min_size(pos2(close_x.round(), by), vec2(bw, bh));

    let i_min = ui.interact(r_min, ui.id().with("w95-caption-min"), Sense::click());
    let i_max = ui.interact(r_max, ui.id().with("w95-caption-max"), Sense::click());
    let i_close = ui.interact(r_close, ui.id().with("w95-caption-close"), Sense::click());

    let p = ui.painter();
    caption_button(p, r_min, i_min.is_pointer_button_down_on(), i_min.hovered(), CaptionGlyph::Minimize);
    caption_button(
        p,
        r_max,
        i_max.is_pointer_button_down_on(),
        i_max.hovered(),
        if maximized { CaptionGlyph::Restore } else { CaptionGlyph::Maximize },
    );
    caption_button(p, r_close, i_close.is_pointer_button_down_on(), i_close.hovered(), CaptionGlyph::Close);

    let mut action = TitleAction::None;
    if i_min.clicked() {
        action = TitleAction::Minimize;
    } else if i_max.clicked() {
        action = TitleAction::ToggleMaximize;
    } else if i_close.clicked() {
        action = TitleAction::Close;
    }

    if action == TitleAction::None {
        let over_buttons = ui
            .input(|i| i.pointer.hover_pos())
            .map(|pos| r_min.contains(pos) || r_max.contains(pos) || r_close.contains(pos))
            .unwrap_or(false);
        if !over_buttons {
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if resp.double_clicked() {
                action = TitleAction::ToggleMaximize;
            }
        }
    }
    action
}

/// Animated hourglass + label, the Win95 replacement for a modern spinner.
pub fn busy_row(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        let phase = (ui.input(|i| i.time) * 2.5) as i64 % 2 == 0;
        draw_icon(
            ui.painter(),
            rect,
            if phase { Icon::HourglassA } else { Icon::HourglassB },
            true,
        );
        ui.add_space(1.0);
        ui.label(text);
    });
}

/// Returns `true` if the user started dragging the resize grip.
pub fn size_grip(ui: &mut Ui, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(16.0, 16.0), if enabled { Sense::drag() } else { Sense::hover() });
    let p = ui.painter();
    // Engraved diagonal dots in the bottom-right corner.
    let br = rect.right_bottom() - vec2(3.0, 3.0);
    for (i, j) in [(0usize, 0usize), (1, 0), (2, 0), (0, 1), (1, 1), (0, 2)] {
        let x = br.x - (i as f32) * 4.0 - 2.0;
        let y = br.y - (j as f32) * 4.0 - 2.0;
        strip(p, x + 1.0, y + 1.0, x + 3.0, y + 3.0, WHITE);
        strip(p, x, y, x + 2.0, y + 2.0, SHADOW);
    }
    resp.drag_started()
}

/// Win95-style inset status-bar pane. Returns the response rect.
pub fn status_pane(ui: &mut Ui, width: f32, height: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    bevel_edges(ui.painter(), rect, false);
    rect
}

/// Creates a child UI constrained to `rect` (helper for painting custom
/// controls with regular egui widgets inside them).
pub fn child_ui<'a>(ui: &'a mut Ui, rect: Rect) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect))
}

/// Sets the clip rect and font/stroke used inside a white sunken text area.
pub fn style_scroll_list(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 2.0;
}
