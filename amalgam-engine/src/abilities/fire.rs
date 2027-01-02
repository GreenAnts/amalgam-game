use crate::abilities::{
    direction_between, is_amplified, moved_piece_of_kind_at, relevant_after, SidePieces,
};
use crate::board::Board;
use crate::coord::Coord;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, Side};
use crate::rules::{set_has, RayAbilityRules, Rules};
use crate::state::GameState;
use std::ops::ControlFlow;

/// One available fire shot: firing `pair` (in whichever of the two
/// directions along their shared axis `direction` points) eliminates the
/// piece at `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FireOption {
    pub pair: (Coord, Coord),
    pub direction: (i32, i32),
    pub amplified: bool,
    pub target: Coord,
}

/// Every fire shot available to `side` right now, given what (if
/// anything) moved this turn -- `moved = None` means nothing has moved
/// yet this turn, in which case every standing pair with a valid target is
/// offered; otherwise only pairs relevant to the specific move are (see
/// `abilities::relevant_after` and the amplifying-Void check below).
pub fn fire_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: Option<Coord>,
) -> Vec<FireOption> {
    let mine = SidePieces::of(state, side);
    fire_options_after(state, rules, board, &mine, moved.as_slice())
}

/// [`fire_options`] for all of `moved` at once -- a shot is offered, once, if
/// any of them makes it relevant -- reading pieces already listed.
pub(crate) fn fire_options_after(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
    moved: &[Coord],
) -> Vec<FireOption> {
    let mut options = Vec::new();
    let _ = try_for_each_option(state, rules, board, mine, moved, |option| {
        options.push(option);
        ControlFlow::Continue(())
    });
    options
}

/// Whether [`fire_options_after`] would list anything. It runs the same walk
/// and stops at the first shot.
pub(crate) fn has_fire_option(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
    moved: &[Coord],
) -> bool {
    try_for_each_option(state, rules, board, mine, moved, |_| ControlFlow::Break(())).is_break()
}

/// Calls `visit` with each fire shot in turn, until it breaks.
fn try_for_each_option(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
    moved: &[Coord],
    mut visit: impl FnMut(FireOption) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let cfg = &rules.abilities.fire;
    let side = mine.side();
    mine.try_for_each_pair(&cfg.eligible_kinds, Coord::is_adjacent, |a, b| {
        let dir = direction_between(a, b);
        let reverse = (-dir.0, -dir.1);
        let amp_forward = b.step(dir);
        let amp_backward = a.step(reverse);

        let relevant = relevant_after(moved, |m| {
            m == a
                || m == b
                || moved_piece_of_kind_at(state, m, cfg.amplifier_kind, amp_forward)
                || moved_piece_of_kind_at(state, m, cfg.amplifier_kind, amp_backward)
        });
        if !relevant {
            return ControlFlow::Continue(());
        }

        if let Some(option) = ray_option(state, board, side, (a, b), b, dir, cfg) {
            visit(option)?;
        }
        if let Some(option) = ray_option(state, board, side, (a, b), a, reverse, cfg) {
            visit(option)?;
        }
        ControlFlow::Continue(())
    })
}

/// The single target (if any) a ray fired from `fire_from` in `dir` would
/// hit: travels through empty coordinates and friendly pieces harmlessly,
/// stops at the first enemy. An unamplified ray reaching a kind in
/// `blocked_unless_amplified` fizzles with no target at all -- it neither
/// hits that piece nor anything past it.
fn ray_option(
    state: &GameState,
    board: &Board,
    side: Side,
    pair: (Coord, Coord),
    fire_from: Coord,
    dir: (i32, i32),
    cfg: &RayAbilityRules,
) -> Option<FireOption> {
    let amp_square = fire_from.step(dir);
    let amplified = is_amplified(
        state,
        side,
        amp_square,
        cfg.amplifier_kind,
        cfg.amplifier_must_be_friendly,
    );
    let range = if amplified {
        cfg.range_amplified
    } else {
        cfg.range_normal
    };

    let mut current = fire_from;
    for _ in 0..range {
        current = current.step(dir);
        if !board.is_on_board(current) {
            break;
        }
        let occupant = match state.piece_at(current) {
            Some(p) => p,
            None => continue,
        };
        if occupant.side == side {
            continue;
        }
        if !amplified && set_has(&cfg.blocked_unless_amplified, occupant.kind) {
            break;
        }
        return Some(FireOption {
            pair,
            direction: dir,
            amplified,
            target: current,
        });
    }
    None
}

/// Apply a fire shot: remove the piece at `option.target`, reporting the
/// removal to `rec`.
pub(crate) fn apply_fire<R: MutationRecorder>(
    state: &mut GameState,
    option: &FireOption,
    rec: &mut R,
) -> Option<(Coord, Piece)> {
    state
        .remove_piece(rec, option.target)
        .map(|piece| (option.target, piece))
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

    /// Moved from the (now integration-only) `tests/ability_fire.rs`:
    /// exercises `apply_fire`, which became `pub(crate)` closing C-01.
    #[test]
    fn apply_fire_removes_the_target() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Ruby, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Ruby, Side::Square);
        place(&mut state, Coord::new(3, 0), PieceKind::Pearl, Side::Circle);

        let options = fire_options(&state, &rules, &board, Side::Square, None);
        let forward = options.iter().find(|o| o.direction == (1, 0)).unwrap();
        let eliminated = apply_fire(&mut state, forward, &mut NoRecorder).unwrap();

        assert_eq!(eliminated.0, Coord::new(3, 0));
        assert!(state.piece_at(Coord::new(3, 0)).is_none());
    }
}
