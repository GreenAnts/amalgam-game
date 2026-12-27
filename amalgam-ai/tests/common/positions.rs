//! Small positions built by hand, shared by the test binaries that reason about
//! them. Each is the smallest board that shows one thing, with no ability pair
//! and no nexus-capable kind a side does not need, so that its legal actions can
//! be counted and its minimax value worked out on paper. The working -- why each
//! answer is what it is -- is in `reference_oracle.rs`, where it is checked
//! against the reference; the other binaries use these positions as known
//! quantities and say only what they rely on.

use amalgam_engine::PieceKind::{Jade, Pearl, Ruby, Void};
use amalgam_engine::Side::{Circle, Square};
use amalgam_engine::{Board, GameState, Side};

use super::build;

/// Square's Void, one step from Square's goal at (0, 6), and a Circle Pearl far
/// away: the winning step is one of the Void's eight.
pub fn step_onto_goal(board: &Board, to_move: Side) -> GameState {
    build(
        board,
        &[(0, 5, Void, Square), (8, 0, Pearl, Circle)],
        to_move,
    )
}

/// Circle's Void, one step from Circle's goal at (0, -6), and a Square Ruby at
/// the centre that cannot get near it: with Square to move the loss cannot be
/// avoided.
pub fn unstoppable_loss(board: &Board, to_move: Side) -> GameState {
    build(
        board,
        &[(0, 0, Ruby, Square), (0, -5, Void, Circle)],
        to_move,
    )
}

/// Two Square Rubies side by side and a lone Circle Pearl on the diagonal
/// through one step of the pair: one first step opens a second action (a Fire
/// that takes the Pearl and wins by elimination).
pub fn two_action_turn(board: &Board) -> GameState {
    build(
        board,
        &[
            (0, 0, Ruby, Square),
            (1, 0, Ruby, Square),
            (3, 3, Pearl, Circle),
        ],
        Square,
    )
}

/// [`two_action_turn`] with a second Circle Pearl out of everyone's reach, so
/// that the Fire is worth a piece instead of the game.
pub fn two_action_turn_without_a_win(board: &Board) -> GameState {
    build(
        board,
        &[
            (0, 0, Ruby, Square),
            (1, 0, Ruby, Square),
            (3, 3, Pearl, Circle),
            (-9, -3, Pearl, Circle),
        ],
        Square,
    )
}

/// A Square Ruby facing a Circle Pearl with a Circle Ruby behind it: capturing
/// the Pearl is the best first look and loses the Ruby to the recapture.
pub fn recapture(board: &Board) -> GameState {
    build(
        board,
        &[
            (0, 0, Ruby, Square),
            (2, 0, Pearl, Circle),
            (3, 0, Ruby, Circle),
        ],
        Square,
    )
}

/// A Circle Ruby at the tip of the board held in place by three Square pieces,
/// so that Circle has no legal action at all, and a fourth Square piece free to
/// move: whatever it does, Circle is left with nothing to do.
pub fn stuck_ruby(board: &Board, to_move: Side) -> GameState {
    build(
        board,
        &[
            (11, -1, Pearl, Square),
            (11, 0, Void, Square),
            (11, 1, Ruby, Square),
            (-4, 0, Void, Square),
            (12, 0, Ruby, Circle),
        ],
        to_move,
    )
}

/// The longest turn the rules allow, three actions, and the only way to win
/// from here: the Ruby at (3,0) steps to (2,0), the square just beyond the Jade
/// pair (0,0)-(1,0), which makes a Launch available; it is launched back through
/// the pair to (-3,0), where it stands next to the other Ruby, which makes a Fire
/// available along the diagonal; and the Fire takes the only Circle piece.
pub fn three_action_turn(board: &Board) -> GameState {
    build(
        board,
        &[
            (0, 0, Jade, Square),
            (1, 0, Jade, Square),
            (3, 0, Ruby, Square),
            (-4, 1, Ruby, Square),
            (0, -3, Pearl, Circle),
        ],
        Square,
    )
}

/// Two ways for Circle to win, and the slower is listed first.
///
/// The slow one is [`three_action_turn`] turned half way round -- every
/// coordinate negated, the sides exchanged: Circle's Ruby at (-3,0) steps to
/// (-2,0), is launched back through the Jade pair (-1,0)-(0,0) to (3,0), next to
/// the other Ruby at (4,-1), and Fires along the diagonal at the Square Pearl at
/// (0,3). The fast one is a Void one step from Circle's goal at (0,-6): one
/// action.
///
/// The engine lists Moves by where they start, so the Ruby's step (from x = -3)
/// comes before the Void's (from x = 0) -- a search that kept the first win it
/// met would take the slow one.
pub fn slower_win_listed_first(board: &Board) -> GameState {
    build(
        board,
        &[
            (0, 0, Jade, Circle),
            (-1, 0, Jade, Circle),
            (-3, 0, Ruby, Circle),
            (4, -1, Ruby, Circle),
            (0, -5, Void, Circle),
            (0, 3, Pearl, Square),
        ],
        Circle,
    )
}
