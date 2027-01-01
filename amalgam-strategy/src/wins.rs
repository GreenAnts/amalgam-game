//! Checks no search depth may miss: a win now, a win that cannot be stopped,
//! and the most one turn can take.

use std::collections::HashMap;

use amalgam_engine::{Action, Board, GameState, PieceKind, Rules, SearchPosition, Side};

use crate::knowledge::value;
use crate::turns::{enumerate_turns, visit_turns, Turn};

/// A winning turn for the side to move in `state`, if there is one.
pub fn winning_turn(state: &GameState, rules: &Rules, board: &Board) -> Option<Vec<Action>> {
    let side = state.current_side();
    let mut pos = SearchPosition::new(state, rules, board).ok()?;
    let mut found = None;
    visit_turns(&mut pos, side, &mut |pos, path| {
        if pos.last_win().is_some_and(|w| w.winner == side) {
            found = Some(path.to_vec());
            return false;
        }
        true
    });
    found
}

pub(crate) fn state_of(board: &Board, turn: &Turn, to_move: Side) -> GameState {
    GameState::from_position(board, turn.pieces.iter().copied(), to_move).expect("legal position")
}

/// A turn for the side to move after which every reply still leaves it an
/// immediate win. Only turns that threaten to win are tried.
pub fn forced_win_in_two(state: &GameState, rules: &Rules, board: &Board) -> Option<Vec<Action>> {
    let me = state.current_side();
    let mut pos = SearchPosition::new(state, rules, board).ok()?;
    let turns = enumerate_turns(&mut pos);
    'turns: for turn in &turns {
        if turn.win.is_some() {
            continue;
        }
        // The threat: were it my move again, could I win?
        if winning_turn(&state_of(board, turn, me), rules, board).is_none() {
            continue;
        }
        let theirs = state_of(board, turn, me.opposite());
        let Ok(mut reply_pos) = SearchPosition::new(&theirs, rules, board) else {
            continue;
        };
        let mut replies = enumerate_turns(&mut reply_pos);
        // Replies that remove something are the likeliest to stop it.
        replies.sort_by_key(|r| r.pieces.len());
        for reply in &replies {
            match reply.win {
                Some(w) if w.winner == me => continue,
                Some(_) => continue 'turns,
                None => {}
            }
            if winning_turn(&state_of(board, reply, me), rules, board).is_none() {
                continue 'turns;
            }
        }
        return Some(turn.actions.clone());
    }
    None
}

/// The most material the side to move can remove with one turn, and whether
/// it can win outright.
pub(crate) fn best_blow(state: &GameState, rules: &Rules, board: &Board) -> (f32, bool) {
    let me = state.current_side();
    let mut theirs: [i32; 7] = [0; 7];
    for p in state.pieces().values() {
        if p.side != me {
            theirs[p.kind as usize] += 1;
        }
    }
    let kinds: HashMap<usize, PieceKind> = state
        .pieces()
        .values()
        .map(|p| (p.kind as usize, p.kind))
        .collect();
    let Ok(mut pos) = SearchPosition::new(state, rules, board) else {
        return (0.0, false);
    };
    let (mut best, mut wins) = (0.0f32, false);
    visit_turns(&mut pos, me, &mut |pos, _| {
        if pos.last_win().is_some_and(|w| w.winner == me) {
            wins = true;
            return false;
        }
        let mut left = theirs;
        for (_, p) in pos.pieces() {
            if p.side != me {
                left[p.kind as usize] -= 1;
            }
        }
        let lost: f32 = left
            .iter()
            .enumerate()
            .filter(|(_, &n)| n > 0)
            .map(|(k, &n)| n as f32 * value(kinds[&k]))
            .sum();
        best = best.max(lost);
        true
    });
    (best, wins)
}
