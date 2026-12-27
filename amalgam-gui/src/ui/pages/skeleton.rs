//! Placeholder building blocks for pages that are laid out but not built.
//! Cards are data (`const` arrays in each page), so replacing a placeholder
//! with real content never means untangling drawing code.

use crate::icons::{self, Icon};
use crate::nav::Page;
use crate::theme::{FontRole, Theme};
use crate::ui::widgets::{hit, muted, panel, spaced_text};
use crate::ui::ShellAction;
use eframe::egui::{pos2, vec2, Align2, Rect, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// Works today.
    Ready,
    /// Part of the design, not built yet.
    Planned,
}

#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub icon: Icon,
    pub title: &'static str,
    pub body: &'static str,
    pub availability: Availability,
    /// Where a click goes; only honoured when `Ready`.
    pub target: Option<Page>,
    /// The page's main call to action.
    pub primary: bool,
}

const GAP: f32 = 16.0;
const MIN_CARD_WIDTH: f32 = 250.0;
pub const CARD_HEIGHT: f32 = 132.0;

/// Cards per row for `width`, never narrower than a readable card.
pub fn columns(width: f32) -> usize {
    (((width + GAP) / (MIN_CARD_WIDTH + GAP)).floor() as usize).clamp(1, 4)
}

/// Lays `cards` out in a responsive grid starting at the top of `rect`.
pub fn card_grid(
    ui: &Ui,
    rect: Rect,
    theme: &Theme,
    cards: &[Card],
    actions: &mut Vec<ShellAction>,
) {
    let cols = columns(rect.width());
    let width = (rect.width() - GAP * (cols - 1) as f32) / cols as f32;
    for (i, card) in cards.iter().enumerate() {
        let (col, row) = (i % cols, i / cols);
        let origin = rect.min + vec2(col as f32 * (width + GAP), row as f32 * (CARD_HEIGHT + GAP));
        draw_card(
            ui,
            Rect::from_min_size(origin, vec2(width, CARD_HEIGHT)),
            theme,
            card,
            i,
            actions,
        );
    }
}

fn draw_card(
    ui: &Ui,
    rect: Rect,
    theme: &Theme,
    card: &Card,
    key: usize,
    actions: &mut Vec<ShellAction>,
) {
    let painter = ui.painter();
    let p = &theme.palette;
    let clickable = card.availability == Availability::Ready && card.target.is_some();
    let response = hit(ui, rect, ("card", key), clickable);
    let hovered = clickable && response.hovered();
    let dim = card.availability != Availability::Ready;
    let ink = |color| if dim { muted(color) } else { color };

    let border = if card.primary {
        p.brass
    } else if hovered {
        p.brass_soft
    } else {
        p.border_soft
    };
    panel(
        painter,
        rect,
        if hovered { p.surface2 } else { p.surface1 },
        border,
        8.0,
    );
    icons::paint(
        painter,
        eframe::egui::Rect::from_min_size(rect.min + vec2(16.0, 16.0), vec2(24.0, 24.0)),
        card.icon,
        ink(if card.primary {
            p.brass_bright
        } else {
            p.text_dim
        }),
    );
    painter.text(
        pos2(rect.min.x + 52.0, rect.min.y + 28.0),
        Align2::LEFT_CENTER,
        card.title,
        theme.font(FontRole::Title),
        ink(p.text),
    );
    let galley = painter.layout(
        card.body.to_owned(),
        theme.font(FontRole::Body),
        ink(p.text_dim),
        rect.width() - 32.0,
    );
    painter.galley(
        pos2(rect.min.x + 16.0, rect.min.y + 56.0),
        galley,
        ink(p.text_dim),
    );

    if card.availability == Availability::Planned {
        spaced_text(
            painter,
            pos2(rect.max.x - 14.0, rect.max.y - 14.0),
            Align2::RIGHT_CENTER,
            "PLANNED",
            theme.font(FontRole::Micro),
            p.text_faint,
            1.0,
        );
    }

    let clicked = clickable && response.clicked();
    if card.availability == Availability::Planned {
        response.on_hover_text("Planned: not built yet");
    }
    if let (true, Some(target)) = (clicked, card.target) {
        actions.push(ShellAction::Go(target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_stay_readable_from_the_minimum_to_a_large_window() {
        // The content panel is ~816 wide at the 1100px minimum window and
        // ~1300 at the 1600px reference.
        assert_eq!(columns(816.0), 3);
        assert_eq!(columns(1316.0), 4);
        assert_eq!(columns(200.0), 1, "never fewer than one column");
    }
}
