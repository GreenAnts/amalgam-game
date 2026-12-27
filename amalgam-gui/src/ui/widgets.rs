//! Small custom-drawn controls and text helpers. The game page is painted
//! (rather than assembled from stock egui widgets) so it can match the
//! mockup's look; everything stylistic still comes from the [`Theme`].

use crate::icons::{self, Icon};
use crate::theme::{with_alpha, Theme};
use eframe::egui::{
    pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Response,
    Rounding, Sense, Stroke, Ui,
};
use std::hash::Hash;

/// A colour dimmed to read as unavailable (muted, never hidden).
pub fn muted(color: Color32) -> Color32 {
    with_alpha(color, 110)
}

pub fn panel(painter: &Painter, rect: Rect, fill: Color32, border: Color32, radius: f32) {
    painter.rect(
        rect,
        Rounding::same(radius),
        fill,
        Stroke::new(1.0_f32, border),
    );
}

pub fn divider(painter: &Painter, from: Pos2, to: Pos2, color: Color32) {
    painter.line_segment([from, to], Stroke::new(1.0_f32, color));
}

/// Text with letter-spacing, which egui has no native support for. Used for
/// the small-caps headings; returns the rectangle it covered.
pub fn spaced_text(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    spacing: f32,
) -> Rect {
    let galleys: Vec<_> = text
        .chars()
        .map(|ch| painter.layout_no_wrap(ch.to_string(), font.clone(), color))
        .collect();
    let width = galleys.iter().map(|g| g.size().x).sum::<f32>()
        + spacing * galleys.len().saturating_sub(1) as f32;
    let height = galleys.iter().map(|g| g.size().y).fold(0.0, f32::max);
    let left = match align.x() {
        Align::Min => pos.x,
        Align::Center => pos.x - width / 2.0,
        Align::Max => pos.x - width,
    };
    let top = match align.y() {
        Align::Min => pos.y,
        Align::Center => pos.y - height / 2.0,
        Align::Max => pos.y - height,
    };
    let mut x = left;
    for galley in galleys {
        let advance = galley.size().x;
        painter.galley(pos2(x, top), galley, color);
        x += advance + spacing;
    }
    Rect::from_min_size(pos2(left, top), vec2(width, height))
}

/// An interactive region. Disabled regions still receive hover so they can
/// explain themselves with a tooltip.
pub fn hit(ui: &Ui, rect: Rect, key: impl Hash, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, ui.id().with(key), sense);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A square icon button. Returns true when clicked (never when disabled).
pub fn icon_button(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    key: impl Hash,
    icon: Icon,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let response = hit(ui, rect, key, enabled);
    let p = &theme.palette;
    let hovered = enabled && response.hovered();
    if hovered {
        panel(
            ui.painter(),
            rect,
            p.surface2,
            p.brass_soft,
            theme.metrics.control_radius,
        );
    }
    let color = if !enabled {
        muted(p.text_faint)
    } else if hovered {
        p.text
    } else {
        p.text_dim
    };
    icons::paint(ui.painter(), rect.shrink(rect.width() * 0.13), icon, color);
    let clicked = enabled && response.clicked();
    if !tooltip.is_empty() {
        response.on_hover_text(tooltip);
    }
    clicked
}

/// A strip/top-bar icon button with an *active* state (a panel it controls is
/// open, or it is the current page). Returns true when clicked.
#[allow(clippy::too_many_arguments)]
pub fn strip_button(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    key: impl Hash,
    icon: Icon,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let response = hit(ui, rect, key, enabled);
    let p = &theme.palette;
    let hovered = enabled && response.hovered();
    if active {
        panel(ui.painter(), rect, p.surface1, p.brass_soft, 8.0);
    } else if hovered {
        panel(ui.painter(), rect, p.surface2, p.border_soft, 8.0);
    }
    let color = if !enabled {
        muted(p.text_faint)
    } else if active {
        p.brass_bright
    } else if hovered {
        p.text
    } else {
        p.text_dim
    };
    icons::paint(ui.painter(), rect.shrink(rect.width() * 0.22), icon, color);
    let clicked = enabled && response.clicked();
    if !tooltip.is_empty() {
        response.on_hover_text(tooltip);
    }
    clicked
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    /// The one main action on a surface.
    Primary,
    Secondary,
    /// Leaves or discards something.
    Danger,
}

/// A labelled button. Disabled buttons are plainly inert: flat, dim, no
/// border highlight. Returns true when clicked.
#[allow(clippy::too_many_arguments)]
pub fn button(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    key: impl Hash,
    label: &str,
    style: ButtonStyle,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let response = hit(ui, rect, key, enabled);
    let p = &theme.palette;
    let hovered = enabled && response.hovered();
    let on_brass = match theme.mode {
        crate::theme::ColorMode::Dark => p.bg0,
        crate::theme::ColorMode::Light => Color32::WHITE,
    };
    let (fill, border, ink) = if !enabled {
        (
            with_alpha(p.surface_deep, 110),
            with_alpha(p.border_soft, 90),
            muted(p.text_faint),
        )
    } else {
        match style {
            ButtonStyle::Primary => (
                if hovered { p.brass_bright } else { p.brass },
                p.brass_bright,
                on_brass,
            ),
            ButtonStyle::Secondary => (
                if hovered { p.surface2 } else { p.surface1 },
                if hovered { p.brass_soft } else { p.border },
                p.text,
            ),
            ButtonStyle::Danger => (
                if hovered { p.surface2 } else { p.surface1 },
                with_alpha(p.danger_text, if hovered { 230 } else { 150 }),
                p.danger_text,
            ),
        }
    };
    panel(
        ui.painter(),
        rect,
        fill,
        border,
        theme.metrics.control_radius + 1.0,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme.font(crate::theme::FontRole::Body),
        ink,
    );
    let clicked = enabled && response.clicked();
    if !tooltip.is_empty() {
        response.on_hover_text(tooltip);
    }
    clicked
}
