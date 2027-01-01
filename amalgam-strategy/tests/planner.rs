//! The planning bot plays whole, legal turns, and the same ones every time.

use amalgam_engine::{turn, Action, Board, Coord, GameState, Piece, Rules, Side, TurnStage};
use amalgam_strategy::setups::fast_start;
use amalgam_strategy::Strategist;

/// `turns` turns of the bot playing both sides.
fn game(start: &GameState, turns: usize) -> Vec<Vec<Action>> {
    let (rules, board) = (Rules::standard(), Board::standard());
    let mut state = start.clone();
    let mut bot = Strategist::new(2);
    (0..turns)
        .map(|_| {
            let side = state.current_side();
            let choice = bot.choose_turn(&state, &rules, &board);
            assert!(!choice.actions.is_empty(), "the bot has a turn");
            assert!(!choice.plan.is_empty(), "and says what it is for");
            for action in &choice.actions {
                turn::apply_action(&mut state, &rules, &board, side, action.clone())
                    .expect("legal");
            }
            assert_eq!(state.current_side(), side.opposite(), "a whole turn");
            assert_eq!(state.turn().stage, TurnStage::Start);
            choice.actions
        })
        .collect()
}

#[test]
fn the_same_position_always_gets_the_same_turns() {
    let board = Board::standard();
    let start = fast_start(&board, 0, 2);
    // The same position with its pieces put down in another order.
    let mut pieces: Vec<(Coord, Piece)> = start.pieces().iter().map(|(a, p)| (*a, *p)).collect();
    pieces.sort_by_key(|(at, _)| (at.y, at.x));
    let again = GameState::from_position(&board, pieces.into_iter().rev(), Side::Square)
        .expect("the same position");
    assert_eq!(game(&start, 2), game(&again, 2));
}

#[test]
fn a_turn_already_under_way_is_left_alone() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let mut state = fast_start(&board, 0, 0);
    // Find a first action that leaves the turn open.
    let open = turn::legal_actions(&state, &rules, &board, Side::Square)
        .into_iter()
        .find(|action| {
            let mut after = state.clone();
            turn::apply_action(&mut after, &rules, &board, Side::Square, action.clone()).is_ok()
                && after.current_side() == Side::Square
        })
        .expect("some action leaves a follow-up");
    turn::apply_action(&mut state, &rules, &board, Side::Square, open).expect("legal");
    let choice = Strategist::new(2).choose_turn(&state, &rules, &board);
    assert!(choice.actions.is_empty());
}
