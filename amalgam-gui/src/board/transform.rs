//! The one and only mapping between source space and the screen.
//!
//! Every board draw call and every hit-test goes through [`BoardTransform`];
//! no other code scales, offsets or rotates board coordinates. Rotation (a
//! planned view option) is a field here, so supporting it later means
//! changing this file's input, not any caller.

use super::geometry::{
    coord_to_source, grid_to_source, source_to_grid, ALL_SOURCE_COORDS, BOARD_COORD_SPACING,
    BOARD_SOURCE_HEIGHT, BOARD_SOURCE_WIDTH,
};
use amalgam_engine::Coord;
use eframe::egui::{emath::Rot2, pos2, Pos2, Rect};

const SOURCE_CENTER: Pos2 = pos2(BOARD_SOURCE_WIDTH / 2.0, BOARD_SOURCE_HEIGHT / 2.0);

/// Fraction of one coordinate spacing within which a pointer counts as
/// "on" a coordinate.
const HIT_RADIUS_SPACINGS: f32 = 0.45;

#[derive(Debug, Clone, Copy)]
pub struct BoardTransform {
    origin: Pos2,
    scale: f32,
    rotation: Rot2,
}

impl BoardTransform {
    /// `square` is where the (square) board artwork is drawn; `rotation` is
    /// the view rotation in radians about the board centre.
    pub fn new(square: Rect, rotation: f32) -> Self {
        Self {
            origin: square.center(),
            scale: square.width() / BOARD_SOURCE_WIDTH,
            rotation: Rot2::from_angle(rotation),
        }
    }

    pub fn source_to_screen(&self, p: Pos2) -> Pos2 {
        self.origin + self.rotation * ((p - SOURCE_CENTER) * self.scale)
    }

    pub fn screen_to_source(&self, p: Pos2) -> Pos2 {
        SOURCE_CENTER + (self.rotation.inverse() * (p - self.origin)) / self.scale
    }

    /// A length in source units, as screen points.
    pub fn len(&self, source_len: f32) -> f32 {
        source_len * self.scale
    }

    pub fn coord_to_source(&self, coord: Coord) -> Option<Pos2> {
        coord_to_source(coord).map(|(x, y)| pos2(x, y))
    }

    pub fn coord_to_screen(&self, coord: Coord) -> Option<Pos2> {
        self.coord_to_source(coord)
            .map(|source| self.source_to_screen(source))
    }

    /// A position in continuous grid space (the engine's coordinates, but
    /// fractional) on the screen: where the corners of an area's box go.
    pub fn grid_to_screen(&self, gx: f32, gy: f32) -> Pos2 {
        let (sx, sy) = grid_to_source(gx, gy);
        self.source_to_screen(pos2(sx, sy))
    }

    /// The grid position under a screen point, to test it against an area's
    /// box. Unlike [`Self::nearest_coord`] it answers for any point, between
    /// intersections included.
    pub fn screen_to_grid(&self, screen: Pos2) -> (f32, f32) {
        let source = self.screen_to_source(screen);
        source_to_grid(source.x, source.y)
    }

    /// The board coordinate under a screen point, if any. Pure geometry: no
    /// engine query, so it is safe to call every frame.
    pub fn nearest_coord(&self, screen: Pos2) -> Option<Coord> {
        let source = self.screen_to_source(screen);
        let mut best: Option<(Coord, f32)> = None;
        for &(x, y, sx, sy) in ALL_SOURCE_COORDS {
            let d2 = (source.x - sx).powi(2) + (source.y - sy).powi(2);
            if best.is_none_or(|(_, bd)| d2 < bd) {
                best = Some((Coord::new(x, y), d2));
            }
        }
        best.and_then(|(coord, d2)| {
            (d2 <= (BOARD_COORD_SPACING * HIT_RADIUS_SPACINGS).powi(2)).then_some(coord)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    fn square(side: f32) -> Rect {
        Rect::from_min_size(pos2(37.0, 11.0), vec2(side, side))
    }

    #[test]
    fn source_screen_round_trip_at_any_scale_and_rotation() {
        for side in [400.0, 892.0, 1900.0] {
            for rotation in [0.0, 0.5, std::f32::consts::FRAC_PI_2, 3.0] {
                let xf = BoardTransform::new(square(side), rotation);
                let p = pos2(123.0, 987.0);
                let back = xf.screen_to_source(xf.source_to_screen(p));
                assert!((back - p).length() < 1e-2, "{side} {rotation}: {back:?}");
            }
        }
    }

    #[test]
    fn every_board_coordinate_hits_itself_at_any_scale_and_rotation() {
        // The "no duplicate transforms" guarantee: drawing and hit-testing
        // share one mapping, so a coordinate's drawn position always hits it.
        for side in [420.0, 892.0] {
            for rotation in [0.0, 1.0, std::f32::consts::PI] {
                let xf = BoardTransform::new(square(side), rotation);
                for &(x, y, _, _) in ALL_SOURCE_COORDS {
                    let c = Coord::new(x, y);
                    let screen = xf.coord_to_screen(c).expect("generated coord");
                    assert_eq!(xf.nearest_coord(screen), Some(c));
                }
            }
        }
    }

    #[test]
    fn grid_and_screen_round_trip_and_agree_with_coordinates_at_any_scale_and_rotation() {
        for side in [420.0, 892.0] {
            for rotation in [0.0, 0.7, std::f32::consts::PI] {
                let xf = BoardTransform::new(square(side), rotation);
                for (gx, gy) in [(0.0, 0.0), (2.5, -3.5), (-7.25, 4.0)] {
                    let back = xf.screen_to_grid(xf.grid_to_screen(gx, gy));
                    assert!((back.0 - gx).abs() < 1e-3 && (back.1 - gy).abs() < 1e-3);
                }
                // A whole-number grid position is exactly a coordinate.
                for &(x, y, _, _) in ALL_SOURCE_COORDS {
                    let by_grid = xf.grid_to_screen(x as f32, y as f32);
                    let by_coord = xf.coord_to_screen(Coord::new(x, y)).unwrap();
                    assert!((by_grid - by_coord).length() < 0.05, "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn points_between_coordinates_hit_nothing() {
        let xf = BoardTransform::new(square(892.0), 0.0);
        let a = xf.coord_to_screen(Coord::new(0, 0)).unwrap();
        let b = xf.coord_to_screen(Coord::new(1, 0)).unwrap();
        assert_eq!(xf.nearest_coord(a + (b - a) * 0.5), None);
        assert_eq!(xf.nearest_coord(pos2(-50.0, -50.0)), None);
    }

    #[test]
    fn rotating_a_quarter_turn_moves_east_to_south() {
        let xf = BoardTransform::new(square(892.0), std::f32::consts::FRAC_PI_2);
        let c = xf.coord_to_screen(Coord::new(0, 0)).unwrap();
        let east = xf.coord_to_screen(Coord::new(1, 0)).unwrap();
        // Source +x (east) rotates onto screen +y under a +90 degree turn.
        assert!((east.x - c.x).abs() < 1e-2 && east.y > c.y);
    }
}
