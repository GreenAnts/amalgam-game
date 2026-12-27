//! Deterministic helpers shared by the engine's own randomized tests.
//!
//! No external RNG crate: a fixed-seed xorshift keeps every test exactly
//! reproducible and keeps `amalgam-engine` dependency-free.

use crate::board::{Board, STANDARD_COORDS};
use crate::coord::Coord;
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::Rules;
use crate::state::{GameState, Phase};
use crate::turn::{apply_action, legal_actions, Action};

pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// A random position: a dense cluster of pieces around a random centre.
///
/// Not necessarily *reachable* in play -- that is the point. Dense clusters
/// make the adjacency-driven rules (passive eliminations, portal swaps,
/// launches, the four abilities) actually fire, which a sparse or
/// opening-like position rarely does. Tests built on this should assert
/// their own coverage so a corpus that quietly stops exercising a rule
/// fails loudly instead of passing vacuously.
pub(crate) fn random_position(rng: &mut Rng, board: &Board) -> GameState {
    let (cx, cy) = STANDARD_COORDS[rng.below(STANDARD_COORDS.len())];
    let mut window: Vec<Coord> = STANDARD_COORDS
        .iter()
        .filter(|(x, y)| (x - cx).abs() <= 3 && (y - cy).abs() <= 3)
        .map(|&(x, y)| Coord::new(x, y))
        .collect();
    window.sort();
    // Gems are weighted up so ability pairs are common; the special
    // pieces stay rare enough not to crowd them out.
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Jade,
        PieceKind::Amalgam,
        PieceKind::Void,
        PieceKind::Portal,
    ];
    let count = (6 + rng.below(10)).min(window.len());
    let mut pieces = Vec::new();
    for _ in 0..count {
        let coord = window.swap_remove(rng.below(window.len()));
        let side = if rng.below(2) == 0 {
            Side::Square
        } else {
            Side::Circle
        };
        pieces.push((coord, Piece::new(kinds[rng.below(kinds.len())], side)));
    }
    let to_move = if rng.below(2) == 0 {
        Side::Square
    } else {
        Side::Circle
    };
    GameState::from_position(board, pieces, to_move).expect("window coordinates are on the board")
}

pub(crate) fn kind_name(action: &Action) -> &'static str {
    match action {
        Action::Move { .. } => "Move",
        Action::Swap(_) => "Swap",
        Action::Launch { .. } => "Launch",
        Action::Fire(_) => "Fire",
        Action::Wave(_) => "Wave",
        Action::Sap(_) => "Sap",
        Action::EndTurn => "EndTurn",
    }
}

/// The dense copy inside `state`'s piece map says exactly what the map says
/// (`PieceMap::mirror_matches_map`). Asked wherever a corpus produces a state
/// by a path that writes pieces -- after an apply, after an undo -- because
/// that copy is the one structure whose drift `==` on two states cannot see.
pub(crate) fn assert_pieces_coherent(state: &GameState, context: &str) {
    assert!(
        state.pieces.mirror_matches_map(),
        "{context}: the dense copy of the pieces has drifted from the map"
    );
}

/// Everything but `history`, field by field. Destructured exhaustively on
/// purpose: a field added to `GameState` later is a compile error here until
/// someone decides whether it belongs in the comparison.
pub(crate) fn assert_same_except_history(a: &GameState, b: &GameState, context: &str) {
    let GameState {
        pieces: a_pieces,
        phase: a_phase,
        current_side: a_side,
        turn_number: a_turn_number,
        setup: a_setup,
        turn: a_turn,
        last_win: a_win,
        history: _,
    } = a;
    let GameState {
        pieces: b_pieces,
        phase: b_phase,
        current_side: b_side,
        turn_number: b_turn_number,
        setup: b_setup,
        turn: b_turn,
        last_win: b_win,
        history: _,
    } = b;
    assert_eq!(a_pieces, b_pieces, "{context}: pieces");
    // Equal maps say nothing about the dense copy kept beside each one, and
    // that copy is what nearly every read of a square goes through, so each
    // is asserted on its own. Every corpus that compares two states here
    // therefore checks it at every state it compares.
    assert_pieces_coherent(a, context);
    assert_pieces_coherent(b, context);
    assert_eq!(a_phase, b_phase, "{context}: phase");
    assert_eq!(a_side, b_side, "{context}: current side");
    assert_eq!(a_turn_number, b_turn_number, "{context}: turn number");
    assert_eq!(a_setup, b_setup, "{context}: setup");
    assert_eq!(a_turn, b_turn, "{context}: turn context");
    assert_eq!(a_win, b_win, "{context}: last win");
    assert_eq!(a.position_hash(), b.position_hash(), "{context}: hash");
}

/// The launch-then-fire position from the engine's own turn tests: a launched
/// Ruby lands beside another Ruby, and the new pair can fire at an enemy. It
/// reaches `PostLaunch` deterministically, which random clusters almost never
/// do. With `circle_survives` the opponent keeps a second piece, so the fire
/// does not end the game; without it, the fire is an elimination win.
pub(crate) fn launch_then_fire_position(board: &Board, circle_survives: bool) -> GameState {
    let mut state = GameState::from_position(board, std::iter::empty(), Side::Square)
        .expect("an empty position is always valid");
    let mut pieces = vec![
        (0, 0, PieceKind::Jade, Side::Square),
        (1, 0, PieceKind::Jade, Side::Square),
        (-1, 0, PieceKind::Ruby, Side::Square), // the piece that gets launched
        (4, 0, PieceKind::Ruby, Side::Square),  // beside the landing square
        (5, 0, PieceKind::Pearl, Side::Circle), // what the resulting pair fires at
    ];
    if circle_survives {
        pieces.push((0, 6, PieceKind::Amalgam, Side::Circle)); // keeps the opponent alive
    }
    for (x, y, kind, side) in pieces {
        state.editor_set_piece(Coord::new(x, y), Piece::new(kind, side));
    }
    state
}

/// A Portal swap that sets up a follow-up: the Ruby at (0, 0) trades places
/// with the Portal at (6, 6), lands beside the Ruby at (7, 6), and the new pair
/// can fire east at the Pearl. A swap changes two coordinates at once, so the
/// ability enumerators are asked about both -- the one case where they are,
/// and one that random clusters almost never reach.
pub(crate) fn swap_then_fire_position(board: &Board) -> GameState {
    let mut state = GameState::from_position(board, std::iter::empty(), Side::Square)
        .expect("an empty position is always valid");
    for (x, y, kind, side) in [
        (6, 6, PieceKind::Portal, Side::Square),
        (0, 0, PieceKind::Ruby, Side::Square), // the swap partner: golden, not a Portal
        (7, 6, PieceKind::Ruby, Side::Square), // the Ruby the swapped-in one lands beside
        (9, 6, PieceKind::Pearl, Side::Circle), // what the new pair fires at
        (0, -6, PieceKind::Amalgam, Side::Circle), // keeps the opponent alive
    ] {
        state.editor_set_piece(Coord::new(x, y), Piece::new(kind, side));
    }
    state
}

/// Three steps in four, prefer any action but a plain move when one exists,
/// so the deep multi-stage turns (move, then launch, then an ability) are
/// reached instead of being drowned out by the far more numerous moves.
/// `actions` must not be empty.
pub(crate) fn pick_ability_biased<'a>(actions: &'a [Action], rng: &mut Rng) -> &'a Action {
    let non_moves: Vec<&Action> = actions
        .iter()
        .filter(|a| !matches!(a, Action::Move { .. }))
        .collect();
    if !non_moves.is_empty() && rng.below(4) != 0 {
        non_moves[rng.below(non_moves.len())]
    } else {
        &actions[rng.below(actions.len())]
    }
}

/// The launch that opens the hand-authored two-step turn in
/// `launch_then_fire_position`: the Ruby at (-1, 0) launched to (3, 0).
pub(crate) fn the_launch(state: &GameState, rules: &Rules, board: &Board) -> Action {
    legal_actions(state, rules, board, state.current_side())
        .into_iter()
        .find(|a| {
            matches!(a, Action::Launch { option, target }
                if option.launched_from == Coord::new(-1, 0) && *target == Coord::new(3, 0))
        })
        .expect("the launch to (3, 0) is available")
}

/// The fire that follows it.
pub(crate) fn the_fire(state: &GameState, rules: &Rules, board: &Board) -> Action {
    legal_actions(state, rules, board, state.current_side())
        .into_iter()
        .find(|a| matches!(a, Action::Fire(_)))
        .expect("the newly formed pair can fire")
}

/// The two-step turn played out with the opponent's last piece gone: a
/// finished game, won by elimination.
pub(crate) fn finished_game(rules: &Rules, board: &Board) -> GameState {
    let mut state = launch_then_fire_position(board, false);
    let launch = the_launch(&state, rules, board);
    apply_action(&mut state, rules, board, Side::Square, launch).unwrap();
    let fire = the_fire(&state, rules, board);
    apply_action(&mut state, rules, board, Side::Square, fire).unwrap();
    assert_eq!(state.phase(), Phase::GameOver);
    state
}
