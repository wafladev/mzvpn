//! Application icon: the official Windows 95 logo from the bundled SVG source
//! (`src/assets/windows-95-logo.svg`), pre-rendered into raw RGBA bitmaps.
//!
//! The 22x18 title-bar bitmap and the 112x91 login bitmap are drawn in the
//! interface. The square 16..256 px bitmaps feed the egui window icon and the
//! multi-resolution `.ico` written for the tray and shortcuts.

pub const SIZE: u32 = 64;

/// Title-bar logo (22x18 RGBA, hard pixels).
pub const TITLE_W: usize = 22;
pub const TITLE_H: usize = 18;
pub const TITLE_RGBA: &[u8] = include_bytes!("assets/logo_title.rgba");

/// Login-page logo (112x91 RGBA, hard pixels).
pub const LOGIN_W: usize = 112;
pub const LOGIN_H: usize = 91;
pub const LOGIN_RGBA: &[u8] = include_bytes!("assets/logo_login.rgba");

/// Square window/tray icons: (edge length, RGBA pixels).
const ICONS: [(usize, &[u8]); 7] = [
    (16, include_bytes!("assets/icon16.rgba")),
    (24, include_bytes!("assets/icon24.rgba")),
    (32, include_bytes!("assets/icon32.rgba")),
    (48, include_bytes!("assets/icon48.rgba")),
    (64, include_bytes!("assets/icon64.rgba")),
    (128, include_bytes!("assets/icon128.rgba")),
    (256, include_bytes!("assets/icon256.rgba")),
];

/// Returns the 64x64 RGBA bitmap used for the window icon.
pub fn rgba() -> Vec<u8> {
    ICONS[4].1.to_vec()
}

fn write_ico_image(data: &mut Vec<u8>, size: usize, pixels: &[u8]) {
    // BITMAPINFOHEADER (height doubled: XOR + AND masks)
    data.extend_from_slice(&40u32.to_le_bytes());
    data.extend_from_slice(&(size as i32).to_le_bytes());
    data.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&32u16.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    data.extend_from_slice(&((size * size * 4) as u32).to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    // Pixels, bottom-up BGRA.
    for row in (0..size).rev() {
        for col in 0..size {
            let idx = (row * size + col) * 4;
            data.push(pixels[idx + 2]);
            data.push(pixels[idx + 1]);
            data.push(pixels[idx]);
            data.push(pixels[idx + 3]);
        }
    }
    // AND mask: fully transparent pixels are marked; alpha takes care of the rest.
    let mask_stride = (size + 31) / 32 * 4;
    for row in (0..size).rev() {
        let mut line = vec![0u8; mask_stride];
        for col in 0..size {
            let alpha = pixels[(row * size + col) * 4 + 3];
            if alpha == 0 {
                line[col / 8] |= 0x80 >> (col % 8);
            }
        }
        data.extend_from_slice(&line);
    }
}

/// Writes a 32-bit Windows icon file with 16 to 256 px images.
pub fn write_ico(path: &std::path::Path) -> std::io::Result<()> {
    use std::io::Write;

    let mut images: Vec<(usize, Vec<u8>)> = Vec::with_capacity(ICONS.len());
    for (size, pixels) in ICONS {
        let mut img = Vec::new();
        write_ico_image(&mut img, size, pixels);
        images.push((size, img));
    }

    let mut data = Vec::new();
    // ICONDIR
    data.extend_from_slice(&0u16.to_le_bytes()); // reserved
    data.extend_from_slice(&1u16.to_le_bytes()); // icon
    data.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = 6 + 16 * images.len();
    for (size, img) in &images {
        // ICONDIRENTRY (0 means 256 px for the width/height bytes)
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        data.push(dim);
        data.push(dim);
        data.push(0); // palette colours
        data.push(0); // reserved
        data.extend_from_slice(&1u16.to_le_bytes()); // planes
        data.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        data.extend_from_slice(&(img.len() as u32).to_le_bytes());
        data.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += img.len();
    }
    for (_, img) in &images {
        data.extend_from_slice(img);
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    file.write_all(&data)
}

/// Writes `windows95vpn.ico` next to the data and the executable so Explorer
/// and shortcuts can use it.
pub fn ensure_icon_files(data_dir: &std::path::Path) {
    let _ = write_ico(&data_dir.join("windows95vpn.ico"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let _ = write_ico(&dir.join("windows95vpn.ico"));
        }
    }
}
