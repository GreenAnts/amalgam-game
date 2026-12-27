use crate::abilities::{direction_between, eligible_pairs, is_amplified, is_pair_relevant};
use crate::attack::resolve_attack;
use crate::board::Board;
use crate::coord::Coord;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::{LaunchAbilityRules, Rules};
use crate::state::GameState;

/// One available launch: the piece currently at `launched_from` (which
/// may belong to *either* side) can be sent to any coordinate in
/// `targets`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LaunchOption {
    pub pair: (Coord, Coord),
    pub launched_from: Coord,
    pub direction: (i32, i32),
    pub amplified: bool,
    pub targets: Vec<Coord>,
}

/// Every launch available to `side` right now, given what (if anything)
/// moved this turn. Relevance differs slightly from the other three
/// abilities: it's also triggered by the to-be-launched piece itself
/// having just moved into place (see `abilities::is_pair_relevant` for
/// the shared "pair member moved" half of this check).
pub fn launch_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: Option<Coord>,
) -> Vec<LaunchOption> {
    let cfg = &rules.abilities.launch;
    let pairs = eligible_pairs(state, side, &cfg.eligible_kinds, Coord::is_adjacent);

    let mut options = Vec::new();
    for (j1, j2) in pairs {
        let dir = direction_between(j1, j2);
        let reverse = (-dir.0, -dir.1);
        let base_relevant = is_pair_relevant(moved, j1, j2)
            || moved_void_adjacent_to_either(state, moved, cfg.amplifier_kind, j1, j2);

        // Forward: the piece just beyond j2 (continuing away from j1)
        // launches, searching for targets starting from j1 and flying in
        // `reverse` (back through the pair and out past j1).
        let forward_launch_piece = j2.step(dir);
        if state.piece_at(forward_launch_piece).is_some() {
            let relevant = base_relevant || moved == Some(forward_launch_piece);
            if relevant {
                if let Some(opt) = launch_option(
                    state,
                    board,
                    side,
                    (j1, j2),
                    forward_launch_piece,
                    j1,
                    reverse,
                    cfg,
                ) {
                    options.push(opt);
                }
            }
        }

        // Backward: the piece just beyond j1 (continuing away from j2)
        // launches, searching from j2, flying in `dir`.
        let backward_launch_piece = j1.step(reverse);
        if state.piece_at(backward_launch_piece).is_some() {
            let relevant = base_relevant || moved == Some(backward_launch_piece);
            if relevant {
                if let Some(opt) = launch_option(
                    state,
                    board,
                    side,
                    (j1, j2),
                    backward_launch_piece,
                    j2,
                    dir,
                    cfg,
                ) {
                    options.push(opt);
                }
            }
        }
    }
    options
}

fn moved_void_adjacent_to_either(
    state: &GameState,
    moved: Option<Coord>,
    amplifier_kind: PieceKind,
    j1: Coord,
    j2: Coord,
) -> bool {
    let landed_at = match moved {
        Some(m) => m,
        None => return false,
    };
    if !(landed_at.is_adjacent(j1) || landed_at.is_adjacent(j2)) {
        return false;
    }
    match state.piece_at(landed_at) {
        Some(p) => p.kind == amplifier_kind,
        None => false,
    }
}

#[allow(clippy::too_many_arguments)] // internal helper: threads the same shared ability context (state/board/side/rules/cfg) every sibling ability function does
fn launch_option(
    state: &GameState,
    board: &Board,
    side: Side,
    pair: (Coord, Coord),
    launched_from: Coord,
    search_start: Coord,
    dir: (i32, i32),
    cfg: &LaunchAbilityRules,
) -> Option<LaunchOption> {
    let launched_kind = state.piece_at(launched_from)?.kind;

    let amp_square = search_start.step(dir);
    let amplified = is_amplified(
        state,
        side,
        amp_square,
        cfg.amplifier_kind,
        cfg.amplifier_must_be_friendly,
    );

    let targets = launch_targets(
        state,
        board,
        side,
        search_start,
        dir,
        amplified,
        launched_kind,
        cfg,
    );

    if targets.is_empty() {
        None
    } else {
        Some(LaunchOption {
            pair,
            launched_from,
            direction: dir,
            amplified,
            targets,
        })
    }
}

/// Every coordinate a piece of `launched_kind` could be launched to,
/// searching outward from `start` in `dir`: unlike a ray-based ability,
/// this does *not* stop at the first obstacle -- every coordinate within
/// range is checked independently, so a launch can leap over
/// intermediate pieces and offer several discrete landing spots along one
/// direction.
#[allow(clippy::too_many_arguments)] // see launch_option above
fn launch_targets(
    state: &GameState,
    board: &Board,
    side: Side,
    start: Coord,
    dir: (i32, i32),
    amplified: bool,
    launched_kind: PieceKind,
    cfg: &LaunchAbilityRules,
) -> Vec<Coord> {
    let range = if amplified {
        cfg.range_amplified
    } else {
        cfg.range_normal
    };
    let launched_is_restricted = cfg.golden_restricted_landing_kinds.contains(&launched_kind);

    let mut targets = Vec::new();
    let mut current = start;
    for _ in 0..range {
        current = current.step(dir);
        if !board.is_on_board(current) {
            break;
        }
        if launched_is_restricted && !board.is_golden(current) {
            continue;
        }

        match state.piece_at(current) {
            Some(occupant) => {
                if occupant.side == side {
                    continue; // cannot land on a friendly piece
                }
                let occupant_is_restricted =
                    cfg.golden_restricted_landing_kinds.contains(&occupant.kind);
                if launched_is_restricted != occupant_is_restricted
                    && !cfg
                        .landing_restriction_exceptions
                        .contains(&(launched_kind, occupant.kind))
                {
                    continue; // launched piece and occupant must match on this restriction,
                              // unless this exact (launched, occupant) pair is exempted
                }
                targets.push(current);
            }
            None => {
                targets.push(current);
            }
        }
    }
    targets
}

/// The outcome of a launch: whatever was eliminated by landing directly
/// on it, plus whatever the launched piece's own post-landing attack
/// eliminated.
pub struct LaunchResult {
    pub landing_elimination: Option<(Coord, Piece)>,
    pub attack_eliminations: Vec<(Coord, Piece)>,
}

/// Apply a launch to a specific `target` drawn from `option.targets`:
/// eliminate whatever's already there (if anything), move the launched
/// piece there, then resolve its own attack from the new position.
/// Returns `None` if `target` isn't one of `option.targets`, or if
/// `option.launched_from` no longer holds a piece.
///
/// Not `pub`: this is an implementation-level mutator that assumes the
/// caller (`turn::apply_launch_action`) already validated the option
/// against the current board. It intentionally does not itself re-check
/// legality, so it must never be reachable from outside this crate --
/// see the `GameState` doc comment on why authoritative mutation is
/// funneled through `turn::apply_action`.
///
/// Every failure path here is checked *before* `state` is touched, so a
/// `None` return is guaranteed to leave `state` unchanged. This used to
/// remove whatever occupied `target` before confirming a piece still sat
/// at `option.launched_from`, so a stale option could clear the landing
/// square and then return `None` as if nothing had happened.
pub(crate) fn apply_launch<R: MutationRecorder>(
    state: &mut GameState,
    rules: &Rules,
    board: &Board,
    option: &LaunchOption,
    target: Coord,
    rec: &mut R,
) -> Option<LaunchResult> {
    if !option.targets.contains(&target) {
        return None;
    }
    if !state.pieces.contains_key(&option.launched_from) {
        return None;
    }

    let landing_elimination = state.remove_piece(rec, target).map(|piece| (target, piece));

    let launched_piece = state
        .remove_piece(rec, option.launched_from)
        .expect("presence just checked above");
    state.place_piece(rec, target, launched_piece);

    let attack_eliminations = resolve_attack(state, rules, board, target, rec);

    Some(LaunchResult {
        landing_elimination,
        attack_eliminations,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Board;
    use crate::mutation::NoRecorder;
    use crate::piece::Piece;
    use crate::rules::Rules;

    fn empty_state() -> GameState {
        GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid")
    }

    fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
        state.editor_set_piece(coord, Piece::new(kind, side));
    }

    /// Moved from the (now integration-only) `tests/ability_launch.rs`:
    /// exercises `apply_launch`, which became `pub(crate)` closing C-01.
    #[test]
    fn launch_can_land_on_and_eliminate_an_enemy() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
        place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle); // enemy: landable, eliminated on landing

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let backward = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .unwrap();
        assert!(backward.targets.contains(&Coord::new(3, 0)));

        let result = apply_launch(
            &mut state,
            &rules,
            &board,
            backward,
            Coord::new(3, 0),
            &mut NoRecorder,
        )
        .unwrap();
        assert_eq!(result.landing_elimination.unwrap().0, Coord::new(3, 0));
        assert_eq!(
            state.piece_at(Coord::new(3, 0)).unwrap().kind,
            PieceKind::Ruby
        ); // the launched piece is now there
    }

    #[test]
    fn post_landing_attack_eliminates_beyond_the_landing_square() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
        // (2,0) is empty and adjacent to an enemy non-portal at (2,1)
        place(&mut state, Coord::new(2, 1), PieceKind::Pearl, Side::Circle);

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let backward = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .unwrap();
        assert!(backward.targets.contains(&Coord::new(2, 0)));

        let result = apply_launch(
            &mut state,
            &rules,
            &board,
            backward,
            Coord::new(2, 0),
            &mut NoRecorder,
        )
        .unwrap();
        assert!(result.landing_elimination.is_none());
        assert_eq!(result.attack_eliminations.len(), 1);
        assert_eq!(result.attack_eliminations[0].0, Coord::new(2, 1));
    }

    #[test]
    fn apply_launch_rejects_a_target_not_in_the_option() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let backward = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .unwrap();

        let result = apply_launch(
            &mut state,
            &rules,
            &board,
            backward,
            Coord::new(50, 50),
            &mut NoRecorder,
        );
        assert!(result.is_none());
        assert!(
            state.piece_at(Coord::new(-1, 0)).is_some(),
            "nothing should move on a rejected apply"
        );
    }

    /// Regression test for a real non-atomic-mutation bug (review finding
    /// C-01/A): a stale or malformed `LaunchOption` (one whose
    /// `launched_from` no longer holds a piece -- e.g. built from a state
    /// snapshot that's since changed) used to still eliminate whatever
    /// occupied `target` *before* discovering there was nothing to
    /// launch, leaving state silently missing a piece even though the
    /// function reported failure via `None`. Since `apply_launch` is only
    /// reachable from outside this module through `turn::apply_action`'s
    /// freshly-sourced options today, this exact path isn't reachable
    /// through normal play -- but the function's own contract (`None` on
    /// failure) should still mean *no* mutation happened, not "some
    /// mutation happened, but not the useful kind."
    #[test]
    fn apply_launch_leaves_state_untouched_when_launched_from_is_empty() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
        place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle); // occupies the would-be landing square

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let real_option = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .unwrap();

        // Construct an option identical except `launched_from` now points
        // at an empty square -- exactly the "stale option" scenario --
        // rather than mutating `state` to match, so the real piece at
        // (-1, 0) stays put and its survival can itself be asserted on.
        let stale_option = LaunchOption {
            launched_from: Coord::new(-1, 1), // empty
            ..real_option.clone()
        };

        let result = apply_launch(
            &mut state,
            &rules,
            &board,
            &stale_option,
            Coord::new(3, 0),
            &mut NoRecorder,
        );
        assert!(result.is_none());
        assert!(
            state.piece_at(Coord::new(3, 0)).is_some(),
            "a rejected launch must not clear the landing square"
        );
        assert!(
            state.piece_at(Coord::new(-1, 0)).is_some(),
            "a rejected launch must not touch the untouched source piece either"
        );
    }

    #[test]
    fn void_can_land_on_and_eliminate_an_enemy_portal() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 1), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 2), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(-1, 0), PieceKind::Void, Side::Square);
        // A non-golden landing square: this must work because Void is
        // exempted from the golden-restricted-landing match, not because
        // the square happens to satisfy it some other way.
        place(
            &mut state,
            Coord::new(2, 3),
            PieceKind::Portal,
            Side::Circle,
        );
        assert!(!board.is_golden(Coord::new(2, 3)));

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let launch = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .expect("the Void launch should be available");
        assert!(
            launch.targets.contains(&Coord::new(2, 3)),
            "Void must be able to target an enemy Portal's square"
        );

        let result = apply_launch(
            &mut state,
            &rules,
            &board,
            launch,
            Coord::new(2, 3),
            &mut NoRecorder,
        )
        .unwrap();
        assert_eq!(
            result.landing_elimination,
            Some((
                Coord::new(2, 3),
                Piece::new(PieceKind::Portal, Side::Circle)
            ))
        );
        assert_eq!(
            state.piece_at(Coord::new(2, 3)).unwrap().kind,
            PieceKind::Void
        );
    }

    #[test]
    fn a_non_exempt_piece_still_cannot_eliminate_a_portal_by_landing() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 1), PieceKind::Jade, Side::Square);
        place(&mut state, Coord::new(1, 2), PieceKind::Jade, Side::Square);
        // A Ruby, not a Void: the golden-restriction mismatch must still
        // apply here, so the (Void, Portal) exception cannot have quietly
        // become "anything can land on Portal".
        place(&mut state, Coord::new(-1, 0), PieceKind::Ruby, Side::Square);
        place(
            &mut state,
            Coord::new(2, 3),
            PieceKind::Portal,
            Side::Circle,
        );

        let options = launch_options(&state, &rules, &board, Side::Square, None);
        let launch = options
            .iter()
            .find(|o| o.launched_from == Coord::new(-1, 0))
            .expect("the Ruby launch should be available");
        assert!(
            !launch.targets.contains(&Coord::new(2, 3)),
            "a non-exempt piece must still be unable to land on an enemy Portal"
        );
    }
}
