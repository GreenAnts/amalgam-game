//! Font installation. Fonts are embedded (no runtime I/O, no network).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

/// Family name of the serif display face (titles, player and piece names).
pub const DISPLAY_FAMILY: &str = "amalgam-display";

static DISPLAY_FONT: &[u8] = include_bytes!("../../assets/fonts/Gelasio.ttf");

/// The egui family a [`super::FontRole`] resolves to for display text.
pub fn display_family() -> FontFamily {
    FontFamily::Name(DISPLAY_FAMILY.into())
}

/// Registers the display family on top of egui's built-in fonts. Body and
/// monospace text keep egui's defaults; the display family falls back to the
/// proportional stack for any glyph Gelasio lacks.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        DISPLAY_FAMILY.to_owned(),
        FontData::from_static(DISPLAY_FONT),
    );
    let mut stack = vec![DISPLAY_FAMILY.to_owned()];
    stack.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts.families.insert(display_family(), stack);
    ctx.set_fonts(fonts);
}
