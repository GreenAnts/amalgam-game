use crate::piece::Side;
use crate::rules::{set_has, Rules};
use crate::state::GameState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinMethod {
    ReachedGoal,
    Elimination,
    /// The loser gave up (`turn::resign`). Unlike the other two this is not a
    /// consequence of the board: `check_win` never reports it, and the
    /// pieces alone do not decide it.
    Resignation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinResult {
    pub winner: Side,
    pub method: WinMethod,
}

/// Check whether the game has been won, in the same order the reference
/// implementation checks it: Square reaching its goal, then Circle
/// reaching its goal, then elimination (checked as Circle-has-nothing
/// first, then Square-has-nothing). This ordering only matters in the
/// vanishingly unlikely case where more than one condition becomes true
/// from the same action -- preserved exactly rather than made symmetric.
pub fn check_win(state: &GameState, rules: &Rules) -> Option<WinResult> {
    if reached_goal(state, rules, Side::Square) {
        return Some(WinResult {
            winner: Side::Square,
            method: WinMethod::ReachedGoal,
        });
    }
    if reached_goal(state, rules, Side::Circle) {
        return Some(WinResult {
            winner: Side::Circle,
            method: WinMethod::ReachedGoal,
        });
    }

    let mut square_has_non_exempt = false;
    let mut circle_has_non_exempt = false;
    for piece in state.pieces.values() {
        if set_has(&rules.win.elimination_exempt_kinds, piece.kind) {
            continue;
        }
        match piece.side {
            Side::Square => square_has_non_exempt = true,
            Side::Circle => circle_has_non_exempt = true,
        }
        if square_has_non_exempt && circle_has_non_exempt {
            break;
        }
    }

    if !circle_has_non_exempt {
        return Some(WinResult {
            winner: Side::Square,
            method: WinMethod::Elimination,
        });
    }
    if !square_has_non_exempt {
        return Some(WinResult {
            winner: Side::Circle,
            method: WinMethod::Elimination,
        });
    }

    None
}

fn reached_goal(state: &GameState, rules: &Rules, side: Side) -> bool {
    let goal = match rules.goal_coord(side) {
        Some(c) => c,
        None => return false,
    };
    match state.piece_at(goal) {
        Some(p) => p.kind == rules.pieces.goal_kind && p.side == side,
        None => false,
    }
}
