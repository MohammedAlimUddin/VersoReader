#[cfg(target_os = "linux")]
pub mod wayland;

#[cfg(unix)]
pub mod ipc;

pub mod dialog;
pub mod memory;
pub mod update;

/// Reads the first installed system font with Unicode and Bengali / Indic glyph coverage.
pub fn unicode_font() -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/truetype/noto/NotoSansBengali-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansBengaliUI-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSerifBengali-Regular.ttf",
        "/usr/share/fonts/noto/NotoSansBengali-Regular.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSerif.ttf",
        "/usr/share/fonts/truetype/lohit-bengali/Lohit-Bengali.ttf",
    ]
    .iter()
    .find_map(|path| std::fs::read(path).ok())
}
