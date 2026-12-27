use crate::coord::Coord;
use crate::piece::{Piece, PieceKind, Side};

/// One authoritative fact appended by a successful state mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryEntry {
    SetupPlacement {
        side: Side,
        kind: PieceKind,
        coord: Coord,
    },
    Action {
        turn_number: u32,
        side: Side,
        action: HistoryAction,
    },
}

/// Meaningful action data used for canonical notation serialization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryAction {
    Move {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        eliminated: Vec<(Coord, Piece)>,
    },
    Swap {
        portal: Coord,
        target: Coord,
        target_kind: PieceKind,
        eliminated: Vec<(Coord, Piece)>,
    },
    Fire {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminated: Vec<(Coord, Piece)>,
    },
    Wave {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminated: Vec<(Coord, Piece)>,
    },
    Sap {
        first: Coord,
        second: Coord,
        amplified: bool,
        eliminated: Vec<(Coord, Piece)>,
    },
    Launch {
        kind: PieceKind,
        from: Coord,
        to: Coord,
        amplified: bool,
        eliminated: Vec<(Coord, Piece)>,
    },
}
