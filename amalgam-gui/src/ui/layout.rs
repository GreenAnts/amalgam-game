//! Pure geometry for the pages. No painting, no state: just where every
//! region goes for a given window, derived from [`Metrics`]. The board and
//! everything attached to it form one composition that scales as a unit
//! (LAY-05), so its overlays are positioned from the stage and board rects,
//! never from independent pixel offsets.

use crate::theme::Metrics;
use eframe::egui::{pos2, vec2, Pos2, Rect};

/// Height of the divider block between the F/W/S/L chips and the swap chip.
const DOCK_DIVIDER: f32 = 19.0;
const SWAP_CHIP_HEIGHT: f32 = 37.0;
const PICKER_GAP: f32 = 8.0;
const MIN_BOARD: f32 = 120.0;

/// A board page: the left rail (an icon strip plus an optional panel), the
/// board stage and the right sidebar.
#[derive(Debug, Clone, Copy)]
pub struct GameLayout {
    pub strip: Rect,
    /// Zero-width while no panel is open.
    pub panel: Rect,
    pub right_rail: Rect,
    /// The square the board artwork is drawn into.
    pub board: Rect,
    pub ability_dock: Rect,
    pub setup_picker: Rect,
    /// Bottom-left of the stage: End Turn while playing, the auto-setup
    /// control while setting up.
    pub corner_control: Rect,
    pub opponent: Rect,
    pub opponent_clock: Rect,
    pub player: Rect,
    pub player_clock: Rect,
    /// Top-right anchor for toasts (the toast right-aligns to this x).
    pub toast_right_top: Pos2,
}

impl GameLayout {
    /// `panel_width` is how far the left rail's panel is open right now
    /// (0 when closed); it is a parameter so opening can animate.
    pub fn compute(window: Rect, m: &Metrics, panel_width: f32) -> GameLayout {
        let inner = window.shrink(m.outer);
        let strip = Rect::from_min_size(inner.min, vec2(m.rail_strip, inner.height()));
        let panel = Rect::from_min_size(
            pos2(strip.max.x, inner.min.y),
            vec2(panel_width.max(0.0), inner.height()),
        );
        let right_rail = Rect::from_min_size(
            pos2(inner.max.x - m.rail_right, inner.min.y),
            vec2(m.rail_right, inner.height()),
        );
        let rail_edge = panel.max.x;
        let stage = Rect::from_min_max(
            pos2(rail_edge + m.gap, inner.min.y),
            pos2(right_rail.min.x - m.gap, inner.max.y),
        );

        // The side docks sit just outside the circle, so the board is sized to
        // leave room for them rather than letting them overlap its rim.
        let dock_room = m.ability_rail_width + m.dock_clearance;
        let side = (stage.height() - 4.0)
            .min(stage.width() - 2.0 * dock_room)
            .max(MIN_BOARD);
        let board = Rect::from_center_size(stage.center(), vec2(side, side));

        let dock_height = 4.0 * m.ability_chip_height
            + 3.0 * m.ability_chip_gap
            + DOCK_DIVIDER
            + SWAP_CHIP_HEIGHT;
        let ability_dock = Rect::from_min_size(
            pos2(stage.min.x - m.gap, stage.center().y - dock_height / 2.0),
            vec2(m.ability_rail_width, dock_height),
        );
        let picker_height = 4.0 * m.picker_tile_height + 3.0 * PICKER_GAP;
        let setup_picker = Rect::from_min_size(
            pos2(
                stage.max.x + m.gap - m.ability_rail_width,
                stage.center().y - picker_height / 2.0,
            ),
            vec2(m.ability_rail_width, picker_height),
        );
        let corner_control = Rect::from_min_size(
            pos2(
                stage.min.x - m.gap,
                stage.max.y - m.end_turn_bottom - m.end_turn_height,
            ),
            vec2(m.end_turn_width, m.end_turn_height),
        );

        let ident = vec2(m.player_width, m.player_height);
        let clock = vec2(m.clock_width, m.clock_height);
        let opponent =
            Rect::from_min_size(pos2(stage.min.x, stage.min.y + m.cluster_margin), ident);
        let opponent_clock = Rect::from_min_size(pos2(opponent.min.x, opponent.max.y - 1.0), clock);
        let player = Rect::from_min_size(
            pos2(
                stage.max.x - m.player_width,
                stage.max.y - m.cluster_margin - m.player_height,
            ),
            ident,
        );
        let player_clock = Rect::from_min_size(
            pos2(
                stage.max.x - m.clock_width,
                player.min.y + 1.0 - m.clock_height,
            ),
            clock,
        );

        GameLayout {
            strip,
            panel,
            right_rail,
            board,
            ability_dock,
            setup_picker,
            corner_control,
            opponent,
            opponent_clock,
            player,
            player_clock,
            toast_right_top: pos2(stage.max.x - m.toast_inset, stage.min.y + m.toast_inset),
        }
    }

    /// The strip and its panel together.
    pub fn rail(&self) -> Rect {
        Rect::from_min_max(self.strip.min, pos2(self.panel.max.x, self.strip.max.y))
    }
}

/// Pages without a board: a top bar and the content beneath it.
#[derive(Debug, Clone, Copy)]
pub struct HubLayout {
    pub top_bar: Rect,
    pub content: Rect,
}

impl HubLayout {
    pub fn compute(window: Rect, m: &Metrics) -> HubLayout {
        let inner = window.shrink(m.outer);
        let top_bar = Rect::from_min_size(inner.min, vec2(inner.width(), m.top_bar_height));
        let content = Rect::from_min_max(pos2(inner.min.x, top_bar.max.y + m.gap), inner.max);
        HubLayout { top_bar, content }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ColorMode, Theme, ThemeId};

    fn theme() -> Theme {
        Theme::resolve(ThemeId::Default, ColorMode::Dark)
    }

    fn layout(w: f32, h: f32, panel: f32) -> GameLayout {
        GameLayout::compute(
            Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h)),
            &theme().metrics,
            panel,
        )
    }

    #[test]
    fn at_1600x900_with_the_panel_closed_the_board_takes_the_full_height() {
        let l = layout(1600.0, 900.0, 0.0);
        assert_eq!(l.board.width(), 892.0, "height-limited: 900 - 2*2 - 4");
        assert_eq!(l.board.min.y, 4.0);
        assert_eq!(l.strip.width(), 52.0);
        assert_eq!(l.panel.width(), 0.0);
        let stage_centre = (l.strip.max.x + 4.0 + 1242.0) / 2.0;
        assert!(
            (l.board.center().x - stage_centre).abs() < 0.01,
            "centred in the stage"
        );
    }

    #[test]
    fn a_small_laptop_still_gets_the_board_at_full_height() {
        // 1366x768 and 1280x720 are the screens this was reported on.
        for (w, h) in [(1366.0, 768.0), (1280.0, 720.0)] {
            let l = layout(w, h, 0.0);
            assert_eq!(l.board.width(), h - 8.0, "{w}x{h}: the full height");
        }
        // Narrower than that the width, not the height, limits the board, but
        // it must still fit on screen.
        let l = layout(1024.0, 600.0, 0.0);
        assert!(l.board.min.y >= 0.0 && l.board.max.y <= 600.0);
    }

    #[test]
    fn opening_the_panel_grows_the_rail_and_shrinks_only_the_stage() {
        let closed = layout(1600.0, 900.0, 0.0);
        let open = layout(1600.0, 900.0, 252.0);
        assert_eq!(open.rail().width(), closed.rail().width() + 252.0);
        assert_eq!(open.right_rail, closed.right_rail);
        assert!(open.board.width() <= closed.board.width());
    }

    #[test]
    fn the_board_never_overlaps_the_side_docks_at_any_size_or_panel_state() {
        // LAY-05/LAY-09: the composition scales as a unit instead of overlapping.
        for (w, h) in [
            (960.0, 600.0),
            (1366.0, 768.0),
            (1600.0, 900.0),
            (2560.0, 1440.0),
        ] {
            for panel in [0.0, 252.0] {
                let l = layout(w, h, panel);
                assert!(
                    l.board.min.x >= l.ability_dock.max.x,
                    "{w}x{h} {panel} left dock"
                );
                assert!(
                    l.board.max.x <= l.setup_picker.min.x,
                    "{w}x{h} {panel} right picker"
                );
                assert!(
                    l.board.min.x >= l.rail().max.x,
                    "{w}x{h} {panel} board clears the rail"
                );
                assert!(
                    l.board.max.x <= l.right_rail.min.x,
                    "{w}x{h} {panel} clears the sidebar"
                );
            }
        }
    }

    #[test]
    fn clusters_sit_in_opposite_corners_without_touching_each_other() {
        let l = layout(1366.0, 768.0, 0.0);
        assert!(!l.opponent.intersects(l.player));
        assert!(!l.opponent_clock.intersects(l.player_clock));
    }

    #[test]
    fn hub_pages_have_a_full_width_top_bar_and_content_beneath() {
        for (w, h) in [(960.0, 600.0), (1600.0, 900.0)] {
            let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let hub = HubLayout::compute(window, &theme().metrics);
            assert_eq!(hub.top_bar.width(), w - 4.0);
            assert!(hub.content.min.y > hub.top_bar.max.y);
            assert_eq!(hub.content.max, window.max - vec2(2.0, 2.0));
        }
    }
}
