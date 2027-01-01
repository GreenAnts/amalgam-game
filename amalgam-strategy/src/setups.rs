//! Opening setups that get pieces moving early. The hand-picked `standard`
//! layout was chosen for older rules; it is a fixture for code, rules and speed
//! tests, not a place to learn strategy from.

use amalgam_engine::{Board, Coord, GameState, Piece, PieceKind, Side};

/// The fast setups in `openings.txt`, as (kind, square) for Square.
pub fn fast_setups() -> Vec<Vec<(PieceKind, Coord)>> {
    include_str!("../openings.txt")
        .lines()
        .filter(|l| l.starts_with("0S:"))
        .map(|l| {
            l.split_whitespace()
                .skip(1)
                .map(|part| {
                    let kind = match &part[..1] {
                        "a" => PieceKind::Amber,
                        "j" => PieceKind::Jade,
                        "p" => PieceKind::Pearl,
                        _ => PieceKind::Ruby,
                    };
                    let (x, y) = part[3..part.len() - 1].split_once(',').expect("square");
                    (
                        kind,
                        Coord::new(x.parse().expect("x"), y.parse().expect("y")),
                    )
                })
                .collect()
        })
        .collect()
}

/// A start position from two of the fast setups (numbered from 0; numbers past
/// the last wrap round). Circle's is turned half a turn. Void, Amalgam and
/// Portals start where they always do.
pub fn fast_start(board: &Board, square: usize, circle: usize) -> GameState {
    let setups = fast_setups();
    let fixed = [
        (PieceKind::Void, 0, -12),
        (PieceKind::Amalgam, 0, -6),
        (PieceKind::Portal, -6, -6),
        (PieceKind::Portal, 6, -6),
    ];
    let mut pieces = Vec::new();
    for (side, setup, turn) in [(Side::Square, square, 1), (Side::Circle, circle, -1)] {
        for (kind, x, y) in fixed {
            pieces.push((Coord::new(x * turn, y * turn), Piece::new(kind, side)));
        }
        for &(kind, at) in &setups[setup % setups.len()] {
            pieces.push((Coord::new(at.x * turn, at.y * turn), Piece::new(kind, side)));
        }
    }
    GameState::from_position(board, pieces, Side::Square).expect("setup")
}
