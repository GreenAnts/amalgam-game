use crate::abilities::SidePieces;
use crate::attack::resolve_attack;
use crate::board::Board;
use crate::coord::Coord;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, Side};
use crate::rules::{set_has, Rules};
use crate::state::GameState;

/// One available swap: `initiator` (a piece of a kind in
/// `rules.abilities.swap.initiator_kinds`, e.g. a Portal) may trade places
/// with `partner` (any other piece of the same side, standing on a golden
/// coordinate). Unlike the other abilities, swap has no "relevance to what
/// just moved" gating at all -- it's available whenever a valid pair
/// exists, subject only to the turn-sequencing rule (checked elsewhere)
/// that it can only be a turn's first action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SwapOption {
    pub initiator: Coord,
    pub partner: Coord,
}

/// Every legal swap for `side` right now: every initiator-kind piece
/// paired with every golden-standing non-initiator-kind piece, both
/// belonging to `side`. No distance or path restriction between the two.
pub fn swap_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
) -> Vec<SwapOption> {
    swap_options_among(rules, board, &SidePieces::of(state, side))
}

/// [`swap_options`] from pieces already listed, in ascending order.
pub(crate) fn swap_options_among(
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
) -> Vec<SwapOption> {
    let cfg = &rules.abilities.swap;

    let mut options = Vec::new();
    for (initiator, kind) in mine.iter() {
        if !set_has(&cfg.initiator_kinds, kind) {
            continue;
        }
        for (partner, kind) in mine.iter() {
            if !set_has(&cfg.initiator_kinds, kind) && board.is_golden(partner) {
                options.push(SwapOption { initiator, partner });
            }
        }
    }
    options
}

/// The eliminations caused by both post-swap attacks.
pub struct SwapResult {
    pub from_initiator_square: Vec<(Coord, Piece)>,
    pub from_partner_square: Vec<(Coord, Piece)>,
}

/// Apply a swap: exchange the two pieces' coordinates, then resolve an
/// attack from each of the two new positions (the piece that used to be
/// at `option.initiator` attacks first, then the piece that used to be at
/// `option.partner`, matching the reference implementation's order).
pub(crate) fn apply_swap<R: MutationRecorder>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    option: &SwapOption,
    rec: &mut R,
) -> SwapResult {
    let initiator_piece = state.remove_piece(rec, option.initiator);
    let partner_piece = state.remove_piece(rec, option.partner);

    if let Some(piece) = partner_piece {
        state.place_piece(rec, option.initiator, piece);
    }
    if let Some(piece) = initiator_piece {
        state.place_piece(rec, option.partner, piece);
    }

    let from_initiator_square = resolve_attack(state, rules, board, option.initiator, rec);
    let from_partner_square = resolve_attack(state, rules, board, option.partner, rec);

    SwapResult {
        from_initiator_square,
        from_partner_square,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use crate::mutation::NoRecorder;
    use crate::piece::{Piece, PieceKind};
    use crate::rules::Rules;

    fn empty_state() -> GameState {
        GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid")
    }

    fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
        state.editor_set_piece(coord, Piece::new(kind, side));
    }

    /// Moved from the (now integration-only) `tests/ability_swap.rs`:
    /// exercises `apply_swap`, which became `pub(crate)` closing C-01.
    #[test]
    fn swap_exchanges_positions_and_attacks_from_both_new_squares() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(
            &mut state,
            Coord::new(6, 6),
            PieceKind::Portal,
            Side::Square,
        );
        place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
        // adjacent to (6,6): after the swap a non-portal (Ruby) sits there and eliminates this
        place(&mut state, Coord::new(5, 6), PieceKind::Pearl, Side::Circle);
        // adjacent to (0,0): after the swap a Portal sits there and eliminates this
        place(
            &mut state,
            Coord::new(1, 0),
            PieceKind::Portal,
            Side::Circle,
        );

        let option = SwapOption {
            initiator: Coord::new(6, 6),
            partner: Coord::new(0, 0),
        };
        let result = apply_swap(&mut state, &rules, &board, &option, &mut NoRecorder);

        assert_eq!(
            state.piece_at(Coord::new(6, 6)).unwrap().kind,
            PieceKind::Ruby
        );
        assert_eq!(
            state.piece_at(Coord::new(0, 0)).unwrap().kind,
            PieceKind::Portal
        );
        assert!(state.piece_at(Coord::new(5, 6)).is_none());
        assert!(state.piece_at(Coord::new(1, 0)).is_none());
        assert_eq!(result.from_initiator_square.len(), 1);
        assert_eq!(result.from_partner_square.len(), 1);
    }
}
