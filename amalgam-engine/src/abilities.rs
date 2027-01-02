use crate::board::Board;
use crate::coord::Coord;
use crate::piece::{PieceKind, Side};
use crate::rules::set_has;
use crate::state::GameState;
use std::collections::HashSet;
use std::ops::ControlFlow;

pub mod fire;
pub mod launch;
pub mod sap;
pub mod swap;
pub mod wave;

/// One side's pieces in ascending coordinate order, listed once for everything
/// that reads them: each ability's pair search, swaps and moves. A caller that
/// asks about several of these walks and sorts the board once, not once per
/// question (plan Section 22).
pub(crate) struct SidePieces {
    side: Side,
    pieces: Vec<(Coord, PieceKind)>,
}

impl SidePieces {
    pub(crate) fn of(state: &GameState, side: Side) -> Self {
        let mut pieces = Vec::with_capacity(state.pieces.len());
        for (&coord, &piece) in state.pieces.iter() {
            if piece.side == side {
                pieces.push((coord, piece.kind));
            }
        }
        // `state.pieces` is a HashMap, so without this sort, which coordinate
        // of a pair is visited as its first -- and therefore which member of
        // the resulting pair is stored first -- would depend on the process's
        // randomized hasher rather than the position itself. Every consumer
        // of a pair (fire/wave/sap/launch) already treats both members
        // symmetrically (it explores both directions along the pair
        // regardless of which one is "first"), so fixing the order here cannot
        // change which options are found, only how they are represented --
        // but that representation feeds `Eq`/`Ord`/`Hash` on the resulting
        // `Action`, so it needs to be stable for replay comparison and
        // transposition tables to work at all.
        pieces.sort_unstable_by_key(|&(coord, _)| coord);
        SidePieces { side, pieces }
    }

    pub(crate) fn side(&self) -> Side {
        self.side
    }

    /// Each piece's coordinate and kind, ascending by coordinate.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (Coord, PieceKind)> + '_ {
        self.pieces.iter().copied()
    }

    /// Calls `visit` with every pair of the pieces whose kind is in
    /// `eligible_kinds` and that satisfy `related` (e.g. `Coord::is_adjacent`
    /// for Fire/Wave/Launch, `Coord::is_aligned_with` for Amber Sap), until it
    /// breaks. Each unordered pair comes once, its lower coordinate first, and
    /// the pairs come in ascending order.
    pub(crate) fn try_for_each_pair(
        &self,
        eligible_kinds: &[PieceKind],
        related: fn(Coord, Coord) -> bool,
        mut visit: impl FnMut(Coord, Coord) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        for (index, &(a, a_kind)) in self.pieces.iter().enumerate() {
            if !eligible_kinds.contains(&a_kind) {
                continue;
            }
            for &(b, b_kind) in &self.pieces[index + 1..] {
                if eligible_kinds.contains(&b_kind) && related(a, b) {
                    visit(a, b)?;
                }
            }
        }
        ControlFlow::Continue(())
    }
}

/// True if an ability should be offered given what moved this turn: always if
/// nothing has (`moved` is empty), and otherwise if `relevant` holds for at
/// least one coordinate that did. What makes a coordinate relevant is each
/// ability's own: a member of the pair moved, or an amplifying Void moved into
/// place (where differs per ability), and so on.
///
/// A swap changes two coordinates at once, so both are asked about. That's
/// provably equivalent to the reference implementation's behavior today: a
/// Portal -- which is what one of a swap's two changed coordinates always ends
/// up holding -- can never itself satisfy any of the four abilities' relevance
/// conditions (none of their eligible kinds include Portal, and a Portal is
/// never a Void), so only the other changed coordinate can ever matter in
/// practice. Asking about both stays correct even if that stops being true
/// under a future rule change, rather than silently depending on it.
pub(crate) fn relevant_after(moved: &[Coord], relevant: impl Fn(Coord) -> bool) -> bool {
    moved.is_empty() || moved.iter().any(|&coord| relevant(coord))
}

/// True if the piece that just moved to `moved` landed at `square` and is of
/// `kind`. Used by a relevance check to detect "a Void just moved into the
/// amplifying position" -- separate from `is_amplified`, which checks the
/// *current* board regardless of what just moved (used to determine a shot's
/// actual range/reach once it's established the ability should be offered at
/// all).
pub(crate) fn moved_piece_of_kind_at(
    state: &GameState,
    moved: Coord,
    kind: PieceKind,
    square: Coord,
) -> bool {
    moved == square
        && state
            .piece_at(moved)
            .is_some_and(|piece| piece.kind == kind)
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
            occupant.side != side && (amplified || !set_has(immune_unless_amplified, occupant.kind))
        })
}

/// The (unit) direction from `from` to `to`, given they're adjacent.
pub(crate) fn direction_between(from: Coord, to: Coord) -> (i32, i32) {
    (to.x - from.x, to.y - from.y)
}
