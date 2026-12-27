use std::fmt;

/// A single position on the board, identified by integer offsets from the
/// center point (0,0).
///
/// The board is a graph of coordinates (some "standard", some "golden"), not
/// a grid of squares -- a coordinate is a point pieces occupy, not a cell
/// with area. See `board.rs` for which coordinates are valid and which are
/// golden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Coord {
    pub x: i32,
    pub y: i32,
}

impl Coord {
    pub const fn new(x: i32, y: i32) -> Self {
        Coord { x, y }
    }

    /// True if `other` is one of the 8 coordinates immediately surrounding
    /// this one (Chebyshev distance 1). Pure coordinate math -- does not
    /// check whether either coordinate is actually on the board.
    pub fn is_adjacent(self, other: Coord) -> bool {
        let dx = (self.x - other.x).abs();
        let dy = (self.y - other.y).abs();
        (dx <= 1 && dy <= 1) && !(dx == 0 && dy == 0)
    }

    /// True if `self` and `other` share a row, column, or diagonal, at any
    /// distance. Used by abilities whose two anchor pieces don't need to be
    /// adjacent (e.g. Amber Sap).
    pub fn is_aligned_with(self, other: Coord) -> bool {
        self.x == other.x
            || self.y == other.y
            || (self.x - other.x).abs() == (self.y - other.y).abs()
    }

    /// This coordinate shifted by (dx, dy).
    pub fn offset(self, dx: i32, dy: i32) -> Coord {
        Coord::new(self.x + dx, self.y + dy)
    }

    /// This coordinate shifted by one step in a given direction (see
    /// `DIRECTIONS`).
    pub fn step(self, dir: (i32, i32)) -> Coord {
        self.offset(dir.0, dir.1)
    }
}

impl fmt::Display for Coord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({},{})", self.x, self.y)
    }
}

/// The 8 unit directions used throughout movement, attack, and ability
/// geometry (N, NE, E, SE, S, SW, W, NW as (dx, dy) pairs). This is part of
/// what "a coordinate" *means*, not a tunable rule, so it lives here rather
/// than in `Rules`.
pub const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (0, -1),
    (1, -1),
];
