//! Recorded games come back as they were played, and a thrown-away win is
//! pointed out.

use std::path::Path;

use amalgam_engine::{turn, Board, Rules, Side};
use amalgam_scenarios::{from_game_state, ScenarioDocument};
use amalgam_strategy::record::{bot, play};
use amalgam_strategy::review::{game_file_text, review, GameFile};
use amalgam_strategy::setups::fast_start;
use amalgam_strategy::turns::enumerate_turns;

#[test]
fn a_recorded_game_replays_to_the_same_position() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let start = fast_start(&board, 1, 1);
    let mut square = bot("d1", 1).expect("a bot");
    let mut circle = bot("d1", 2).expect("a bot");
    let record = play(
        start.clone(),
        &rules,
        &board,
        square.as_mut(),
        circle.as_mut(),
        6,
    );
    let document = from_game_state(&start, "test", "test");
    let text = game_file_text(Some(&document), &record.history).expect("text");

    let game = GameFile::parse(&text, None, &rules, &board).expect("reads back");
    assert_eq!(game.turns, record.history);
    let end = game
        .position_after(game.turns.len(), &rules, &board)
        .expect("replays");
    assert_eq!(end.pieces(), record.end.pieces());
}

#[test]
fn a_game_with_no_start_position_is_refused() {
    let (rules, board) = (Rules::standard(), Board::standard());
    assert!(GameFile::parse("1S:pG(1,0)\n", None, &rules, &board).is_err());
}

#[test]
fn pasted_terminal_text_is_read_around_its_clutter() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let pasted = "> :history\n> 1S:jG(1,-10)~(0,-7)\n1C:jG(-1,10)~(-2,8)\n>\n";
    let game =
        GameFile::parse(pasted, Some(fast_start(&board, 0, 0)), &rules, &board).expect("reads");
    assert_eq!(game.turns.len(), 2);
    assert!(game.position_after(2, &rules, &board).is_ok());
}

#[test]
fn a_missed_win_is_pointed_out() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("puzzles/01-win-through_the_guard.json");
    let document = ScenarioDocument::from_path(path).expect("puzzle");
    let start = document
        .to_game_state_with_rules(&board, &rules)
        .expect("start");
    let mut position =
        amalgam_engine::SearchPosition::new(&start, &rules, &board).expect("playable");
    let other = enumerate_turns(&mut position)
        .into_iter()
        .find(|t| t.win.is_none())
        .expect("a turn that does not win");
    let mut after = start.clone();
    for action in other.actions {
        turn::apply_action(&mut after, &rules, &board, Side::Square, action).expect("legal");
    }

    let text =
        game_file_text(Some(&document), &amalgam_engine::format_history(&after)).expect("text");
    let game = GameFile::parse(&text, None, &rules, &board).expect("reads back");
    let found = review(&game, &rules, &board, 1).expect("reviews");
    assert_eq!(found.turns, 1);
    let first = found.findings.first().expect("a finding");
    assert_eq!((first.turn, first.side), (1, Side::Square));
    assert!(first.what.starts_with("missed a win"), "{}", first.what);
}

#[test]
fn a_capture_left_behind_is_pointed_out() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("puzzles/09-gain-remote_strike.json");
    let document = ScenarioDocument::from_path(path).expect("puzzle");
    let start = document
        .to_game_state_with_rules(&board, &rules)
        .expect("start");
    let mut position =
        amalgam_engine::SearchPosition::new(&start, &rules, &board).expect("playable");
    // A turn that takes nothing, though something can be taken.
    let quiet = enumerate_turns(&mut position)
        .into_iter()
        .find(|t| t.win.is_none() && t.pieces.len() == start.pieces().len())
        .expect("a quiet turn");
    let mut after = start.clone();
    for action in quiet.actions {
        turn::apply_action(&mut after, &rules, &board, Side::Square, action).expect("legal");
    }

    let text =
        game_file_text(Some(&document), &amalgam_engine::format_history(&after)).expect("text");
    let game = GameFile::parse(&text, None, &rules, &board).expect("reads back");
    let found = review(&game, &rules, &board, 2).expect("reviews");
    let what = &found.findings.first().expect("a finding").what;
    assert!(what.starts_with("cost material"), "{what}");
}
