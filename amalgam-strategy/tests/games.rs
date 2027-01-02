//! Tactics the bot found in games against the owner must not be lost.

use std::path::Path;

use amalgam_engine::{turn, Board, GameState, Rules, Side};
use amalgam_strategy::review::GameFile;
use amalgam_strategy::Strategist;

fn owners_first_game(rules: &Rules, board: &Board) -> GameFile {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("games/2027-01-01-owner.txt");
    let text = std::fs::read_to_string(path).expect("the game file");
    GameFile::parse(&text, None, rules, board)
        .expect("a game these rules still allow; if the rules changed, drop this test")
}

fn square_pieces(state: &GameState) -> usize {
    state
        .pieces()
        .values()
        .filter(|piece| piece.side == Side::Square)
        .count()
}

/// How many Square pieces a fresh bot removes with Circle's turn `turn_number`.
fn removed_on(turn_number: usize) -> usize {
    let (rules, board) = (Rules::standard(), Board::standard());
    let game = owners_first_game(&rules, &board);
    let mut state = game
        .position_after(turn_number * 2 - 1, &rules, &board)
        .expect("the game replays");
    let before = square_pieces(&state);
    let choice = Strategist::default().choose_turn(&state, &rules, &board);
    for action in choice.actions {
        turn::apply_action(&mut state, &rules, &board, Side::Circle, action).expect("legal");
    }
    before - square_pieces(&state)
}

#[test]
fn takes_the_amalgam_left_in_reach_of_a_sacrifice_launch() {
    assert!(removed_on(15) >= 1);
}

#[test]
fn fires_the_wave_that_removes_three_pieces() {
    assert!(removed_on(31) >= 3);
}
