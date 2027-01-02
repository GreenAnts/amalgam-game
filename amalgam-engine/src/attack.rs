use crate::board::Board;
use crate::coord::{Coord, DIRECTIONS};
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::{set_has, Rules};
use crate::state::GameState;
use std::collections::HashSet;

/// Resolve the attack a piece at `at` makes immediately after arriving
/// there (by move, portal swap, or launch), and apply it: every
/// eliminated enemy piece is removed from the board, each removal reported
/// to `rec`.
///
/// Returns what was eliminated, as (coordinate, piece-that-was-there)
/// pairs, for the caller to log or report -- the pieces themselves are
/// already gone from `state` by the time this returns.
///
/// Ownership-agnostic in the sense that it doesn't check whose turn it is
/// -- it attacks *from* whatever piece currently sits at `at`, on behalf
/// of that piece's own side. Turn legality is enforced elsewhere.
pub(crate) fn resolve_attack<R: MutationRecorder>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    at: Coord,
    rec: &mut R,
) -> Vec<(Coord, Piece)> {
    let attacker = match state.piece_at(at) {
        Some(p) => *p,
        None => return Vec::new(),
    };

    let targets = attack_targets(state, rules, board, at, attacker);

    let mut eliminated = Vec::new();
    for target_coord in targets {
        if let Some(target_piece) = state.remove_piece(rec, target_coord) {
            eliminated.push((target_coord, target_piece));
        }
    }
    eliminated
}

/// Same as `resolve_attack`, but only reports what *would* be eliminated
/// -- does not mutate `state`. Useful for previewing an attack's outcome
/// before committing to it, or validating a claimed outcome against an
/// input command.
pub fn predict_attack(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    at: Coord,
) -> Vec<(Coord, Piece)> {
    let attacker = match state.piece_at(at) {
        Some(p) => *p,
        None => return Vec::new(),
    };

    let targets = attack_targets(state, rules, board, at, attacker);

    let mut seen: HashSet<Coord> = HashSet::new();
    let mut eliminated = Vec::new();
    for target_coord in targets {
        if !seen.insert(target_coord) {
            continue;
        }
        if let Some(target_piece) = state.piece_at(target_coord) {
            eliminated.push((target_coord, *target_piece));
        }
    }
    eliminated
}

/// The coordinates `attacker` (currently sitting at `at`) eliminates,
/// according to whichever attack pattern its kind is configured for:
///
/// - kinds in `rules.attack.omni_kinds` hit every adjacent enemy, of any
///   kind (currently Void).
/// - kinds in `rules.attack.reach_only_same_kind` hit only adjacent
///   enemies of their own *exact* kind, plus enemies of that same kind
///   reachable via the golden-line graph (currently Portal).
/// - every other kind hits adjacent enemies of any kind except those in
///   `reach_only_same_kind` (currently: non-Portal enemies only).
///
/// May contain duplicate coordinates (a golden-line neighbor can also be
/// plain-adjacent) -- `resolve_attack` doesn't care (removing an
/// already-removed coordinate is a no-op), `predict_attack` dedupes.
fn attack_targets(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    at: Coord,
    attacker: Piece,
) -> Vec<Coord> {
    let mut targets = Vec::new();

    if set_has(&rules.attack.omni_kinds, attacker.kind) {
        for &dir in DIRECTIONS.iter() {
            let target = at.step(dir);
            if board.is_on_board(target) && is_enemy(state, attacker.side, target) {
                targets.push(target);
            }
        }
        return targets;
    }

    if set_has(&rules.attack.reach_only_same_kind, attacker.kind) {
        for &dir in DIRECTIONS.iter() {
            let target = at.step(dir);
            if board.is_on_board(target)
                && is_enemy(state, attacker.side, target)
                && matches_kind(state, target, attacker.kind)
            {
                targets.push(target);
            }
        }
        for &target in board.golden_line_neighbors(at) {
            if is_enemy(state, attacker.side, target) && matches_kind(state, target, attacker.kind)
            {
                targets.push(target);
            }
        }
        return targets;
    }

    // Default tier: adjacent enemies of any kind not in reach_only_same_kind.
    for &dir in DIRECTIONS.iter() {
        let target = at.step(dir);
        if board.is_on_board(target)
            && is_enemy(state, attacker.side, target)
            && !kind_in(state, target, &rules.attack.reach_only_same_kind)
        {
            targets.push(target);
        }
    }
    targets
}

fn is_enemy(state: &GameState, attacking_side: Side, coord: Coord) -> bool {
    match state.piece_at(coord) {
        Some(p) => p.side != attacking_side,
        None => false,
    }
}

fn matches_kind(state: &GameState, coord: Coord, kind: PieceKind) -> bool {
    match state.piece_at(coord) {
        Some(p) => p.kind == kind,
        None => false,
    }
}

fn kind_in(state: &GameState, coord: Coord, kinds: &HashSet<PieceKind>) -> bool {
    match state.piece_at(coord) {
        Some(p) => set_has(kinds, p.kind),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use crate::mutation::NoRecorder;
    use crate::piece::Piece;
    use crate::rules::Rules;
    use crate::state::GameState;

    fn empty_state() -> GameState {
        GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid")
    }

    fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
        state.editor_set_piece(coord, Piece::new(kind, side));
    }

    /// Moved from the (now integration-only) `tests/attack.rs`: every test
    /// here exercises `resolve_attack`, which became `pub(crate)` closing
    /// C-01 (public low-level mutators bypassing `turn::apply_action`).
    #[test]
    fn void_eliminates_every_adjacent_enemy_regardless_of_kind() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Void, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Circle);
        place(
            &mut state,
            Coord::new(0, 1),
            PieceKind::Portal,
            Side::Circle,
        ); // void hits portals too
        place(
            &mut state,
            Coord::new(-1, 0),
            PieceKind::Pearl,
            Side::Square,
        ); // friendly: untouched

        let eliminated = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(0, 0),
            &mut NoRecorder,
        );

        assert_eq!(eliminated.len(), 2);
        assert!(state.piece_at(Coord::new(1, 0)).is_none());
        assert!(state.piece_at(Coord::new(0, 1)).is_none());
        assert!(
            state.piece_at(Coord::new(-1, 0)).is_some(),
            "friendly piece should survive"
        );
        assert!(
            state.piece_at(Coord::new(0, 0)).is_some(),
            "the attacker itself should remain"
        );
    }

    #[test]
    fn portal_only_eliminates_enemy_portals_not_other_enemies() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(
            &mut state,
            Coord::new(6, 6),
            PieceKind::Portal,
            Side::Square,
        );
        place(
            &mut state,
            Coord::new(5, 6),
            PieceKind::Portal,
            Side::Circle,
        ); // adjacent enemy portal: eliminated
        place(&mut state, Coord::new(5, 5), PieceKind::Ruby, Side::Circle); // adjacent enemy non-portal: survives
        place(
            &mut state,
            Coord::new(6, 5),
            PieceKind::Portal,
            Side::Square,
        ); // friendly portal: survives

        let eliminated = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(6, 6),
            &mut NoRecorder,
        );

        assert_eq!(eliminated.len(), 1);
        assert_eq!(eliminated[0].0, Coord::new(5, 6));
        assert!(state.piece_at(Coord::new(5, 6)).is_none());
        assert!(
            state.piece_at(Coord::new(5, 5)).is_some(),
            "non-portal enemy should survive"
        );
        assert!(
            state.piece_at(Coord::new(6, 5)).is_some(),
            "friendly portal should survive"
        );
    }

    #[test]
    fn portal_reaches_enemy_portals_via_golden_line_too() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(
            &mut state,
            Coord::new(6, 6),
            PieceKind::Portal,
            Side::Square,
        );
        // (8,9) is a golden-line neighbor of (6,6), not plain-adjacent.
        place(
            &mut state,
            Coord::new(8, 9),
            PieceKind::Portal,
            Side::Circle,
        );

        let eliminated = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(6, 6),
            &mut NoRecorder,
        );

        assert_eq!(eliminated.len(), 1);
        assert_eq!(eliminated[0].0, Coord::new(8, 9));
        assert!(state.piece_at(Coord::new(8, 9)).is_none());
    }

    #[test]
    fn non_portal_non_void_only_eliminates_adjacent_non_portal_enemies() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Circle); // adjacent enemy non-portal: eliminated
        place(
            &mut state,
            Coord::new(0, 1),
            PieceKind::Portal,
            Side::Circle,
        ); // adjacent enemy portal: survives
        place(
            &mut state,
            Coord::new(-1, 0),
            PieceKind::Amber,
            Side::Square,
        ); // friendly: survives

        let eliminated = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(0, 0),
            &mut NoRecorder,
        );

        assert_eq!(eliminated.len(), 1);
        assert_eq!(eliminated[0].0, Coord::new(1, 0));
        assert!(state.piece_at(Coord::new(1, 0)).is_none());
        assert!(
            state.piece_at(Coord::new(0, 1)).is_some(),
            "portal should be immune to a non-portal attacker"
        );
        assert!(state.piece_at(Coord::new(-1, 0)).is_some());
    }

    #[test]
    fn no_piece_at_the_attack_origin_eliminates_nothing() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Circle);

        let eliminated = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(0, 0),
            &mut NoRecorder,
        );
        assert!(eliminated.is_empty());
        assert!(state.piece_at(Coord::new(1, 0)).is_some());
    }

    #[test]
    fn predict_attack_matches_resolve_attack_without_mutating_state() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Void, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Circle);
        place(
            &mut state,
            Coord::new(0, 1),
            PieceKind::Portal,
            Side::Circle,
        );

        let predicted = predict_attack(&state, &rules, &board, Coord::new(0, 0));
        // state is untouched by predict_attack
        assert!(state.piece_at(Coord::new(1, 0)).is_some());
        assert!(state.piece_at(Coord::new(0, 1)).is_some());

        let mut predicted_coords: Vec<Coord> = predicted.iter().map(|(c, _)| *c).collect();
        predicted_coords.sort();

        let resolved = resolve_attack(
            &mut state,
            &rules,
            &board,
            Coord::new(0, 0),
            &mut NoRecorder,
        );
        let mut resolved_coords: Vec<Coord> = resolved.iter().map(|(c, _)| *c).collect();
        resolved_coords.sort();

        assert_eq!(predicted_coords, resolved_coords);
        assert_eq!(predicted.len(), 2);
    }
}
