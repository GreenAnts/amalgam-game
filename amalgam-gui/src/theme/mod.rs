//! Semantic theme system.
//!
//! A *theme* (`ThemeId`) supplies a palette for each *colour mode*
//! (`ColorMode::{Dark, Light}`); the two are independent choices in the UI
//! (theme picker vs. dark/light toggle). Widgets never name raw colours or
//! sizes: they ask the resolved [`Theme`] for a palette colour, a semantic
//! board [`Roles`] colour, a [`Metrics`] layout token, or a [`FontRole`].
//! Adding a theme or retuning the look is a change in this module only.

mod fonts;

pub use fonts::install_fonts;

use amalgam_engine::PieceKind;
use eframe::egui::{self, Color32, FontFamily, FontId, Rounding, Stroke};

/// Which theme is active. Only `Default` exists today; the picker shows a
/// disabled placeholder for the next one (see `ui::chrome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeId {
    #[default]
    Default,
}

impl ThemeId {
    pub fn label(self) -> &'static str {
        match self {
            ThemeId::Default => "Default",
        }
    }
}

/// Light/dark variant. Every theme provides both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorMode {
    #[default]
    Dark,
    Light,
}

impl ColorMode {
    pub fn toggled(self) -> Self {
        match self {
            ColorMode::Dark => ColorMode::Light,
            ColorMode::Light => ColorMode::Dark,
        }
    }
}

/// Raw colour tokens (the mockup's `:root` custom properties).
#[derive(Debug, Clone)]
pub struct Palette {
    pub bg0: Color32,
    pub bg1: Color32,
    /// Centre of the window's radial backdrop.
    pub glow: Color32,
    pub rail: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub surface_deep: Color32,
    pub border: Color32,
    pub border_soft: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub brass: Color32,
    pub brass_bright: Color32,
    pub brass_soft: Color32,
    pub ruby: Color32,
    pub pearl: Color32,
    pub amber: Color32,
    pub jade: Color32,
    pub danger_text: Color32,
    pub piece_amalgam: Color32,
    pub piece_void: Color32,
    pub piece_portal: Color32,
}

impl Palette {
    /// The colour a piece kind is shown in wherever it is named as text (the
    /// notation log, ability markers): the gems keep their art colours.
    pub fn piece(&self, kind: PieceKind) -> Color32 {
        match kind {
            PieceKind::Ruby => self.ruby,
            PieceKind::Pearl => self.pearl,
            PieceKind::Amber => self.amber,
            PieceKind::Jade => self.jade,
            PieceKind::Amalgam => self.piece_amalgam,
            PieceKind::Void => self.piece_void,
            PieceKind::Portal => self.piece_portal,
        }
    }
}

/// Semantic roles for board and interaction presentation (spec VIS-01).
///
/// The board artwork is the same in both colour modes, so these roles are
/// chosen for contrast against it and do not vary with `ColorMode`.
#[derive(Debug, Clone)]
pub struct Roles {
    pub selected: Color32,
    pub available_fill: Color32,
    pub available_stroke: Color32,
    pub hovered_fill: Color32,
    pub hovered_stroke: Color32,
    pub consequence_stroke: Color32,
    pub consequence_fill: Color32,
    pub ghost_stroke: Color32,
    pub ghost_fill: Color32,
    pub source_secondary: Color32,
    /// Backdrop behind piece art outside the board (picker, Action Window),
    /// so pale pieces stay legible in the light colour mode too.
    pub piece_plate: Color32,
}

/// Layout tokens, in logical points. Values mirror the v19 mockup at its
/// 1600x900 reference size.
#[derive(Debug, Clone)]
pub struct Metrics {
    pub outer: f32,
    pub gap: f32,
    /// Width of the left icon strip.
    pub rail_strip: f32,
    /// Extra width the left rail grows by while a panel is open.
    pub rail_panel: f32,
    pub rail_right: f32,
    pub top_bar_height: f32,
    pub panel_radius: f32,
    pub control_radius: f32,
    /// Width of the ability dock and the setup picker.
    pub ability_rail_width: f32,
    pub ability_chip_height: f32,
    pub picker_tile_height: f32,
    pub ability_chip_gap: f32,
    pub end_turn_width: f32,
    pub end_turn_height: f32,
    pub end_turn_bottom: f32,
    pub player_width: f32,
    pub player_height: f32,
    pub clock_width: f32,
    pub clock_height: f32,
    pub cluster_margin: f32,
    pub toast_inset: f32,
    /// Piece sprite size as a multiple of the board's coordinate spacing.
    pub piece_scale: f32,
    /// Extra clearance kept between the board circle and side docks.
    pub dock_clearance: f32,
}

/// Presentation timing (spec 14_ANIMATIONS). One place to tune or disable.
#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub slide_s: f32,
    pub consequence_s: f32,
    pub place_s: f32,
}

impl Motion {
    pub const STANDARD: Motion = Motion {
        slide_s: 0.26,
        consequence_s: 0.24,
        place_s: 0.14,
    };
    /// No animation at all; lets tests assert on final state without a clock.
    #[cfg(test)]
    pub const INSTANT: Motion = Motion {
        slide_s: 0.0,
        consequence_s: 0.0,
        place_s: 0.0,
    };
}

/// Semantic text roles; sizes follow the mockup's type scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    /// "AMALGAM" wordmark.
    Brand,
    /// Page titles (Dashboard, Settings, ...).
    PageTitle,
    /// Piece names in the Action Window.
    Title,
    /// Player names on the board stage.
    PlayerName,
    /// Clock readouts.
    Clock,
    /// Letter-spaced section headings and kickers.
    Heading,
    /// Normal interface text.
    Body,
    /// Dense secondary text.
    Caption,
    /// Smallest legible labels (kickers, key hints).
    Micro,
    /// Ability keycaps.
    Keycap,
    /// Notation and terminal output.
    Mono,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub id: ThemeId,
    pub mode: ColorMode,
    pub palette: Palette,
    pub roles: Roles,
    pub metrics: Metrics,
    pub motion: Motion,
}

impl Theme {
    pub fn resolve(id: ThemeId, mode: ColorMode) -> Theme {
        let palette = match (id, mode) {
            (ThemeId::Default, ColorMode::Dark) => Palette::default_dark(),
            (ThemeId::Default, ColorMode::Light) => Palette::default_light(),
        };
        Theme {
            id,
            mode,
            roles: Roles::for_theme(id),
            palette,
            metrics: Metrics::standard(),
            motion: Motion::STANDARD,
        }
    }

    pub fn font(&self, role: FontRole) -> FontId {
        let display = fonts::display_family();
        match role {
            FontRole::Brand => FontId::new(17.0, display),
            FontRole::PageTitle => FontId::new(24.0, display),
            FontRole::Title => FontId::new(17.0, display),
            FontRole::PlayerName => FontId::new(14.5, display),
            FontRole::Clock => FontId::new(13.0, display),
            FontRole::Heading => FontId::new(10.0, FontFamily::Proportional),
            FontRole::Body => FontId::new(12.5, FontFamily::Proportional),
            FontRole::Caption => FontId::new(10.5, FontFamily::Proportional),
            FontRole::Micro => FontId::new(8.5, FontFamily::Proportional),
            FontRole::Keycap => FontId::new(13.0, display),
            FontRole::Mono => FontId::new(11.5, FontFamily::Monospace),
        }
    }

    /// Applies this theme to egui's global style. Call when the theme or
    /// colour mode changes (and once at startup).
    pub fn apply(&self, ctx: &egui::Context) {
        let p = &self.palette;
        let mut visuals = match self.mode {
            ColorMode::Dark => egui::Visuals::dark(),
            ColorMode::Light => egui::Visuals::light(),
        };
        visuals.panel_fill = p.bg0;
        visuals.window_fill = p.surface1;
        visuals.window_stroke = Stroke::new(1.0_f32, p.border);
        visuals.window_rounding = Rounding::same(self.metrics.panel_radius);
        visuals.extreme_bg_color = p.surface_deep;
        visuals.faint_bg_color = p.surface2;
        visuals.override_text_color = Some(p.text);
        visuals.selection.bg_fill = with_alpha(p.brass, 90);
        visuals.selection.stroke = Stroke::new(1.0_f32, p.brass_bright);
        visuals.hyperlink_color = p.brass_bright;
        let radius = Rounding::same(self.metrics.control_radius);
        for w in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            w.rounding = radius;
        }
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border_soft);
        visuals.widgets.inactive.bg_fill = p.surface2;
        visuals.widgets.inactive.weak_bg_fill = p.surface2;
        visuals.widgets.hovered.bg_fill = p.surface1;
        visuals.widgets.hovered.weak_bg_fill = p.surface1;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.brass_soft);
        ctx.set_visuals(visuals);
    }
}

/// `color` with its alpha replaced (straight alpha, 0..=255).
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Palette {
    fn default_dark() -> Palette {
        Palette {
            bg0: rgb(0x111417),
            bg1: rgb(0x1a2025),
            glow: rgb(0x252c32),
            rail: rgb(0x191e22),
            surface1: rgb(0x22282e),
            surface2: rgb(0x2a3138),
            surface_deep: rgb(0x12171b),
            border: rgb(0x465059),
            border_soft: rgb(0x343d45),
            text: rgb(0xeceff4),
            text_dim: rgb(0xc3cbd1),
            text_faint: rgb(0x9aa3ab),
            brass: rgb(0xc6a874),
            brass_bright: rgb(0xe0c38f),
            brass_soft: rgb(0x8e795b),
            ruby: rgb(0xe4395f),
            pearl: rgb(0xeae0c8),
            amber: rgb(0xf3bf3f),
            jade: rgb(0xa8e685),
            danger_text: rgb(0xd89a9f),
            piece_amalgam: rgb(0xc792ea),
            piece_void: rgb(0x9fa8ff),
            piece_portal: rgb(0x5ed0e3),
        }
    }

    /// First-pass light variant of the default theme (not in the mockup);
    /// warm paper surfaces with the brass accent darkened for contrast.
    fn default_light() -> Palette {
        Palette {
            bg0: rgb(0xe4e0d7),
            bg1: rgb(0xece8df),
            glow: rgb(0xf3efe7),
            rail: rgb(0xf6f3ec),
            surface1: rgb(0xfbf9f4),
            surface2: rgb(0xefeae0),
            surface_deep: rgb(0xe6e1d6),
            border: rgb(0xb4ab9b),
            border_soft: rgb(0xd3ccbd),
            text: rgb(0x1f2328),
            text_dim: rgb(0x444b52),
            text_faint: rgb(0x6c747b),
            brass: rgb(0x8a6a2b),
            brass_bright: rgb(0xa47a1c),
            brass_soft: rgb(0xb79d66),
            ruby: rgb(0xc42a50),
            pearl: rgb(0xa6926a),
            amber: rgb(0xc88f0a),
            jade: rgb(0x5e9b3a),
            danger_text: rgb(0xa8323f),
            piece_amalgam: rgb(0x8e24aa),
            piece_void: rgb(0x3949ab),
            piece_portal: rgb(0x00838f),
        }
    }
}

impl Roles {
    fn for_theme(id: ThemeId) -> Roles {
        match id {
            ThemeId::Default => {
                let pearl = rgb(0xeae0c8);
                let brass = rgb(0xc6a874);
                let ruby = rgb(0xe4395f);
                Roles {
                    selected: rgb(0xe0c38f),
                    available_fill: with_alpha(pearl, 46),
                    available_stroke: with_alpha(pearl, 191),
                    hovered_fill: with_alpha(brass, 118),
                    hovered_stroke: rgb(0xe0c38f),
                    consequence_stroke: with_alpha(ruby, 209),
                    consequence_fill: with_alpha(ruby, 36),
                    ghost_stroke: with_alpha(rgb(0xeeeff4), 171),
                    ghost_fill: with_alpha(rgb(0xeeeff4), 22),
                    source_secondary: with_alpha(brass, 150),
                    piece_plate: rgb(0x2b3135),
                }
            }
        }
    }
}

impl Metrics {
    fn standard() -> Metrics {
        Metrics {
            outer: 2.0,
            gap: 4.0,
            rail_strip: 52.0,
            rail_panel: 252.0,
            rail_right: 352.0,
            top_bar_height: 56.0,
            panel_radius: 7.0,
            control_radius: 5.0,
            ability_rail_width: 52.0,
            ability_chip_height: 43.0,
            picker_tile_height: 76.0,
            ability_chip_gap: 7.0,
            end_turn_width: 136.0,
            end_turn_height: 41.0,
            end_turn_bottom: 54.0,
            player_width: 136.0,
            player_height: 31.0,
            clock_width: 68.0,
            clock_height: 24.0,
            cluster_margin: 10.0,
            toast_inset: 11.0,
            piece_scale: 1.0,
            dock_clearance: 4.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_resolves_in_both_modes() {
        for mode in [ColorMode::Dark, ColorMode::Light] {
            let t = Theme::resolve(ThemeId::Default, mode);
            assert_eq!(t.mode, mode);
            // Text must be legible against the rail in every mode.
            let lum = |c: Color32| c.r() as i32 + c.g() as i32 + c.b() as i32;
            assert!((lum(t.palette.text) - lum(t.palette.rail)).abs() > 300);
        }
    }

    #[test]
    fn board_roles_do_not_depend_on_colour_mode() {
        let dark = Theme::resolve(ThemeId::Default, ColorMode::Dark);
        let light = Theme::resolve(ThemeId::Default, ColorMode::Light);
        assert_eq!(dark.roles.selected, light.roles.selected);
        assert_eq!(
            dark.roles.consequence_stroke,
            light.roles.consequence_stroke
        );
    }

    #[test]
    fn mode_toggle_round_trips() {
        assert_eq!(ColorMode::Dark.toggled().toggled(), ColorMode::Dark);
    }
}
