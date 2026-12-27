//! Board geometry in the SVG's canonical *source space*.
//!
//! `board_visual.rs` is machine-generated at build time from exact anchor
//! coordinates inside the checked-in `Board.svg` (see `build.rs` and
//! `verify_board_geometry.py`). Its float literals carry full extracted
//! precision on purpose: truncating them to satisfy clippy would truncate real
//! geometry, and could reintroduce the drift `verify_board_geometry.py`
//! exists to catch. Nothing outside this module and `transform` knows how a
//! logical `Coord` maps to a position on the artwork.

#[allow(clippy::excessive_precision, dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/board_visual.rs"));
}

pub use generated::{
    coord_to_source, ALL_SOURCE_COORDS, BOARD_COORD_SPACING, BOARD_SOURCE_HEIGHT,
    BOARD_SOURCE_WIDTH, PIECE_ARTBOARD_PX,
};

use amalgam_engine::Coord;
use std::sync::LazyLock;

/// The board's intersections sit on a perfect lattice, so a *fractional* grid
/// position (half a cell from any intersection, which is where the edge of a
/// Wave's or a Sap's box lies) has one well-defined place on the artwork. The
/// lattice is read off three real anchors rather than restated here, and
/// `every_anchor_sits_on_the_lattice` checks all 457 of them against it, so a
/// board that stopped being a lattice would fail the build instead of drawing
/// boxes in the wrong place.
struct Lattice {
    origin: (f32, f32),
    step_x: (f32, f32),
    step_y: (f32, f32),
    /// The inverse of the 2x2 matrix whose columns are `step_x` and `step_y`.
    inverse: [[f32; 2]; 2],
}

static LATTICE: LazyLock<Lattice> = LazyLock::new(|| {
    let at = |x, y| {
        coord_to_source(Coord::new(x, y))
            .expect("the lattice anchors (0, 0), (1, 0) and (0, 1) are board coordinates")
    };
    let (origin, x1, y1) = (at(0, 0), at(1, 0), at(0, 1));
    let step_x = (x1.0 - origin.0, x1.1 - origin.1);
    let step_y = (y1.0 - origin.0, y1.1 - origin.1);
    let det = step_x.0 * step_y.1 - step_y.0 * step_x.1;
    Lattice {
        origin,
        step_x,
        step_y,
        inverse: [
            [step_y.1 / det, -step_y.0 / det],
            [-step_x.1 / det, step_x.0 / det],
        ],
    }
});

/// Where a position in continuous grid space (the engine's integer
/// coordinates, but fractional) lies on the artwork, in source space.
pub fn grid_to_source(gx: f32, gy: f32) -> (f32, f32) {
    let l = &*LATTICE;
    (
        l.origin.0 + gx * l.step_x.0 + gy * l.step_y.0,
        l.origin.1 + gx * l.step_x.1 + gy * l.step_y.1,
    )
}

/// The inverse of [`grid_to_source`]: the grid position under a source-space
/// point.
pub fn source_to_grid(sx: f32, sy: f32) -> (f32, f32) {
    let l = &*LATTICE;
    let (dx, dy) = (sx - l.origin.0, sy - l.origin.1);
    (
        l.inverse[0][0] * dx + l.inverse[0][1] * dy,
        l.inverse[1][0] * dx + l.inverse[1][1] * dy,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_anchor_sits_on_the_lattice() {
        assert_eq!(ALL_SOURCE_COORDS.len(), 457);
        for &(x, y, sx, sy) in ALL_SOURCE_COORDS {
            let (gx, gy) = grid_to_source(x as f32, y as f32);
            assert!(
                (gx - sx).abs() < 0.01 && (gy - sy).abs() < 0.01,
                "({x}, {y}) is at ({sx}, {sy}) on the artwork but the lattice puts it at ({gx}, {gy})"
            );
        }
    }

    #[test]
    fn grid_and_source_space_round_trip_at_fractional_positions() {
        for gx in [-11.0, -3.5, 0.0, 0.5, 2.25, 10.5] {
            for gy in [-9.5, -0.5, 0.0, 1.0, 7.75] {
                let (sx, sy) = grid_to_source(gx, gy);
                let (bx, by) = source_to_grid(sx, sy);
                assert!(
                    (bx - gx).abs() < 1e-3 && (by - gy).abs() < 1e-3,
                    "{gx},{gy}"
                );
            }
        }
    }

    #[test]
    fn one_grid_step_is_one_coordinate_spacing_and_y_runs_up_the_page() {
        let (x0, y0) = grid_to_source(0.0, 0.0);
        let (x1, y1) = grid_to_source(1.0, 0.0);
        let (x2, y2) = grid_to_source(0.0, 1.0);
        let along_x = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        let along_y = ((x2 - x0).powi(2) + (y2 - y0).powi(2)).sqrt();
        assert!((along_x - BOARD_COORD_SPACING).abs() < 0.01);
        assert!((along_y - BOARD_COORD_SPACING).abs() < 0.01);
        assert!(
            y2 < y0,
            "+y is up the page, which is smaller y in source space"
        );
    }
}
