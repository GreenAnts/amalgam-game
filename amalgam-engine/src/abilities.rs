use crate::board::Board;
use crate::coord::Coord;
use crate::piece::{PieceKind, Side};
use crate::state::GameState;
use std::collections::HashSet;

pub mod fire;
pub mod launch;
pub mod sap;
pub mod swap;
pub mod wave;

/// Every pair of `side`'s own pieces whose kind is in `eligible_kinds` and
/// that satisfy `related` (e.g. `Coord::is_adjacent` for Fire/Wave/
/// Launch, `Coord::is_aligned_with` for Amber Sap). Each
/// unordered pair appears once.
pub(crate) fn eligible_pairs(
    state: &GameState,
    side: Side,
    eligible_kinds: &[PieceKind],
    related: fn(Coord, Coord) -> bool,
) -> Vec<(Coord, Coord)> {
    let mut pieces = Vec::new();
    for (&coord, &piece) in state.pieces.iter() {
        if piece.side == side && eligible_kinds.contains(&piece.kind) {
            pieces.push(coord);
        }
    }
    // `state.pieces` is a HashMap, so without this sort, which coordinate
    // ends up labeled `pieces[i]` vs `pieces[j]` below -- and therefore
    // which member of the resulting pair is stored first -- would depend
    // on the process's randomized hasher rather than the position itself.
    // Every consumer of this pair (fire/wave/sap/launch) already
    // treats both members symmetrically (it explores both directions along
    // the pair regardless of which one is "first"), so fixing the order
    // here cannot change which options are found, only how they are
    // represented -- but that representation feeds `Eq`/`Ord`/`Hash` on
    // the resulting `Action`, so it needs to be stable for replay
    // comparison and future transposition tables to work at all.
    pieces.sort_unstable();

    let mut pairs = Vec::new();
    for i in 0..pieces.len() {
        for j in (i + 1)..pieces.len() {
            if related(pieces[i], pieces[j]) {
                pairs.push((pieces[i], pieces[j]));
            }
        }
    }
    pairs
}

/// True if an ability pair involving `member_a`/`member_b` should be
/// offered given what just moved this turn: always true if nothing has
/// moved yet, otherwise true only if the piece that moved is one of the
/// two pair members. (Each ability adds its own further condition on top
/// of this -- e.g. "or an amplifying Void just moved into place" -- since
/// where that Void needs to land differs per ability.)
pub(crate) fn is_pair_relevant(moved: Option<Coord>, member_a: Coord, member_b: Coord) -> bool {
    match moved {
        None => true,
        Some(m) => m == member_a || m == member_b,
    }
}

/// True if the piece that just moved this turn landed at `square` and is
/// of `amplifier_kind`. Used by each ability's relevance check to detect
/// "a Void just moved into the amplifying position" -- separate from
/// `is_amplified`, which checks the *current* board regardless of what
/// just moved (used to determine a shot's actual range/reach once it's
/// established the ability should be offered at all).
pub(crate) fn moved_piece_of_kind_at(
    state: &GameState,
    moved: Option<Coord>,
    kind: PieceKind,
    square: Coord,
) -> bool {
    let landed_at = match moved {
        Some(m) if m == square => m,
        _ => return false,
    };
    match state.piece_at(landed_at) {
        Some(p) => p.kind == kind,
        None => false,
    }
}

/// True if `coord` currently holds a piece of `amplifier_kind` -- and, if
/// `must_be_friendly`, that piece also belongs to `side`. See the
/// `amplifier_must_be_friendly` doc comment on each ability's rules struct
/// for why this differs between abilities.
pub(crate) fn is_amplified(
    state: &GameState,
    side: Side,
    coord: Coord,
    amplifier_kind: PieceKind,
    must_be_friendly: bool,
) -> bool {
    match state.piece_at(coord) {
        Some(p) if p.kind == amplifier_kind => !must_be_friendly || p.side == side,
        _ => false,
    }
}

/// True if an area ability fired by `side` eliminates whatever stands on
/// `coord`: the square is on the board and holds an enemy of `side` that is
/// not immune at this amplification (a kind in `immune_unless_amplified` is
/// spared unless the ability is `amplified`).
///
/// Wave and Sap sweep differently shaped areas but eliminate by this one
/// rule, so they share it rather than each carrying a copy.
pub(crate) fn is_eliminable_enemy(
    state: &GameState,
    board: &Board,
    side: Side,
    coord: Coord,
    amplified: bool,
    immune_unless_amplified: &HashSet<PieceKind>,
) -> bool {
    board.is_on_board(coord)
        && state.piece_at(coord).is_some_and(|occupant| {
            occupant.side != side
                && (amplified || !immune_unless_amplified.contains(&occupant.kind))
        })
}

/// The (unit) direction from `from` to `to`, given they're adjacent.
pub(crate) fn direction_between(from: Coord, to: Coord) -> (i32, i32) {
    (to.x - from.x, to.y - from.y)
}
