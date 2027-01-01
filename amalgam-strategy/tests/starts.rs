//! The starting positions offered for play must stay the fast setups.

use std::path::Path;

use amalgam_engine::{Board, Coord, GameState, Piece, Rules};
use amalgam_scenarios::ScenarioDocument;
use amalgam_strategy::setups::{fast_setups, fast_start};

fn pieces(state: &GameState) -> Vec<(Coord, Piece)> {
    let mut all: Vec<(Coord, Piece)> = state.pieces().iter().map(|(a, p)| (*a, *p)).collect();
    all.sort_by_key(|(at, _)| (at.x, at.y));
    all
}

#[test]
fn start_files_match_the_fast_setups() {
    let (rules, board) = (Rules::standard(), Board::standard());
    assert_eq!(fast_setups().len(), 5);
    for n in 1..=5 {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("starts/setup-{n}.json"));
        let state = ScenarioDocument::from_path(path)
            .expect("a start file")
            .to_game_state_with_rules(&board, &rules)
            .expect("a legal start");
        let expected = fast_start(&board, n - 1, n - 1);
        assert_eq!(pieces(&state), pieces(&expected), "setup-{n}.json");
        assert_eq!(state.current_side(), expected.current_side());
    }
}
