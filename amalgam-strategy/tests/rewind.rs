//! Going back and trying again must not leave the bot remembering the turns
//! that were taken back.

use amalgam_engine::{Board, Rules};
use amalgam_strategy::setups::fast_start;
use amalgam_strategy::Strategist;

#[test]
fn a_position_asked_again_gets_the_same_turn() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let state = fast_start(&board, 0, 0);
    let mut bot = Strategist::new(1);
    let first = bot.choose_turn(&state, &rules, &board);
    // Kept memory would make the third answer look like a repetition, which
    // the bot refuses to play.
    for again in 2..=3 {
        let choice = bot.choose_turn(&state, &rules, &board);
        assert_eq!(choice.actions, first.actions, "time {again}");
    }
}
