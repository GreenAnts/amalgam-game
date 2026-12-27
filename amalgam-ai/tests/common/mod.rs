//! Helpers shared by the integration tests. Each test binary compiles its own
//! copy and uses some of it, so an item unused in one binary is not dead.
#![allow(dead_code)]

pub mod corpus;
pub mod positions;
pub mod reference;
pub mod rng;

use amalgam_ai::{BasicEvaluator, Evaluation, Evaluator};
use amalgam_engine::{Board, Coord, GameState, Piece, PieceKind, SearchPosition, Side};

use self::rng::Rng;

/// One line that says what a position is, for a failure message: whose move,
/// how far into the turn, and every piece in a fixed order -- enough to rebuild
/// it by hand and look.
pub fn describe(state: &GameState) -> String {
    let mut pieces: Vec<(&Coord, &Piece)> = state.pieces().iter().collect();
    pieces.sort_by_key(|(coord, _)| **coord);
    let list: Vec<String> = pieces
        .iter()
        .map(|(c, p)| format!("{:?} {:?} ({},{})", p.side, p.kind, c.x, c.y))
        .collect();
    format!(
        "{:?} to move, {:?} (moved {:?}); {}",
        state.current_side(),
        state.turn().stage,
        state.turn().moved,
        list.join(", ")
    )
}

/// A position from `(x, y, kind, side)` entries, at the start of `to_move`'s
/// turn. Positions built this way are not necessarily reachable in play -- which
/// is the point: a test says exactly what is on the board and nothing else.
pub fn build(board: &Board, pieces: &[(i32, i32, PieceKind, Side)], to_move: Side) -> GameState {
    GameState::from_position(
        board,
        pieces
            .iter()
            .map(|&(x, y, kind, side)| (Coord::new(x, y), Piece::new(kind, side))),
        to_move,
    )
    .expect("the pieces are on the board and on distinct squares")
}

/// The same position seen from the other side of the board: every coordinate
/// negated (a half turn about the centre) and the two sides exchanged, the side
/// to move included. The rules treat the sides alike and the standard board is
/// symmetric about its centre, so a position and its image are the same game
/// played by the other side, and anything the search or an evaluator says about
/// one must be what it says about the other.
pub fn half_turn(state: &GameState, board: &Board) -> GameState {
    GameState::from_position(
        board,
        state.pieces().iter().map(|(coord, piece)| {
            (
                Coord::new(-coord.x, -coord.y),
                Piece::new(piece.kind, piece.side.opposite()),
            )
        }),
        state.current_side().opposite(),
    )
    .expect("the standard board is symmetric about its centre")
}

/// `state`'s pieces in the order its hash map happens to yield them.
pub fn entries(state: &GameState) -> Vec<(Coord, Piece)> {
    state
        .pieces()
        .iter()
        .map(|(coord, piece)| (*coord, *piece))
        .collect()
}

/// The start of `to_move`'s turn with `entries` on the board, inserted in the
/// order given: the same position however they are ordered, built through a
/// different history of the hash map that holds it.
pub fn rebuilt(board: &Board, entries: &[(Coord, Piece)], to_move: Side) -> GameState {
    GameState::from_position(board, entries.iter().copied(), to_move)
        .expect("the entries came from a position on this board")
}

/// `rebuilt`, with the entries put in a random order first.
pub fn shuffled(
    board: &Board,
    entries: &[(Coord, Piece)],
    to_move: Side,
    rng: &mut Rng,
) -> GameState {
    let mut order = entries.to_vec();
    rng.shuffle(&mut order);
    rebuilt(board, &order, to_move)
}

/// Both evaluators, alternating with `index`, so that a corpus is checked under
/// the simple one a hand calculation can follow and under the production one.
pub fn evaluator_for(index: usize) -> Box<dyn Evaluator> {
    if index % 2 == 0 {
        Box::new(BasicEvaluator::default())
    } else {
        Box::new(PieceCount)
    }
}

/// Ten points a piece, own minus the opponent's, and nothing else: no weights,
/// no geometry, no roles. It exists so that a value worked out by hand in a test
/// is a sum that can be done in one's head and does not move when
/// `BasicEvaluator`'s weights are tuned. It satisfies the `Evaluator` contract
/// (pure, antisymmetric, independent of the order pieces are listed in).
pub struct PieceCount;

impl Evaluator for PieceCount {
    fn evaluate(&self, position: &SearchPosition<'_>, perspective: Side) -> Evaluation {
        let balance: i64 = position
            .pieces()
            .map(|(_, piece)| if piece.side == perspective { 10 } else { -10 })
            .sum();
        Evaluation::clamped(balance)
    }
}
