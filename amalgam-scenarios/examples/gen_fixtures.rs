// Provenance/regeneration tool for the fixtures committed under
// `saved_games/`, kept for the same reason `perft.rs` is kept: so a future
// reader doesn't have to trust that these were constructed correctly, they
// can re-derive them. Produces each saved-game fixture by driving the real
// engine -- turn::legal_actions / turn::apply_action -- rather than
// hand-deriving canonical notation, so the committed JSON is exactly what
// the authoritative path actually produces, not a hand-typed approximation
// of it. Deterministic and side-effect-free beyond its own output file, so
// re-running it (`cargo run --example gen_fixtures -p amalgam-scenarios`,
// from anywhere in the workspace) reproduces the committed files
// byte-for-byte; it is not wired into CI and is not meant to run
// automatically.

use amalgam_engine::{format_history_since, turn, Board, Coord, Phase, Rules, Side, WinMethod};
use amalgam_scenarios::{
    load_named, saved_game_from_state, SavedGame, ScenarioDocument, ScenarioSide, SideName,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Resolved against this crate's own manifest directory (the same trick
/// `load_named` uses) rather than a bare relative path, so this produces
/// the same result regardless of the working directory `cargo run` is
/// invoked from.
fn saved_games_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("saved_games")
}

fn side_map(entries: &[(&str, [i32; 2])]) -> ScenarioSide {
    let mut pieces: BTreeMap<String, Vec<[i32; 2]>> = BTreeMap::new();
    for (kind, coord) in entries {
        pieces.entry((*kind).to_owned()).or_default().push(*coord);
    }
    ScenarioSide { pieces }
}

fn main() {
    let board = Board::standard();
    let rules = Rules::standard();
    let dir = saved_games_dir();
    fs::create_dir_all(&dir).expect("create saved_games dir");

    // --- Fixture 1: decisive goal-reaching win -----------------------
    // Circle's Void starts one step from Circle's goal coordinate
    // (Square's fixed Amalgam-start square), which is otherwise empty.
    let circle_goal = rules
        .goal_coord(Side::Circle)
        .expect("standard rules define circle's goal");
    let approach = amalgam_engine::coord::DIRECTIONS
        .iter()
        .map(|&(dx, dy)| circle_goal.offset(dx, dy))
        .find(|&c| board.is_on_board(c))
        .expect("at least one on-board coordinate adjacent to the goal");
    println!("goal-win: circle goal={circle_goal}, approach={approach}");

    let initial = ScenarioDocument {
        name: "goal_win".to_owned(),
        description:
            "Circle's Void steps onto Square's Amalgam-start square to win by reaching the goal."
                .to_owned(),
        current_side: SideName::Circle,
        square: ScenarioSide {
            pieces: BTreeMap::new(),
        },
        circle: side_map(&[("void", [approach.x, approach.y])]),
    };
    let mut state = initial
        .to_game_state_with_rules(&board, &rules)
        .expect("valid goal-win initial position");
    let actions = turn::legal_actions(&state, &rules, &board, Side::Circle);
    let mv = actions
        .iter()
        .find(|a| matches!(a, turn::Action::Move { to, .. } if *to == circle_goal))
        .cloned()
        .expect("moving onto the goal square must be legal here");
    turn::apply_action(&mut state, &rules, &board, Side::Circle, mv).expect("legal move applies");
    assert_eq!(
        state.phase(),
        Phase::GameOver,
        "goal-win fixture must end the game"
    );
    assert_eq!(
        state.last_win().map(|w| (w.winner, w.method)),
        Some((Side::Circle, WinMethod::ReachedGoal)),
        "goal-win fixture must record a ReachedGoal win for circle"
    );
    let history = format_history_since(&state, 0);
    println!("goal-win history: {history:?}");
    let saved = SavedGame::new(initial, history, &rules, &state);
    fs::write(dir.join("goal_win.json"), saved.to_json_pretty().unwrap()).unwrap();

    // --- Fixture 2: chained multi-action turn ending in elimination ---
    // Adapted from the existing `fire_basic` ability fixture, but the
    // second Ruby starts one step short of the pair instead of already
    // adjacent, so the winning turn is two chained atomic actions (a Move
    // that *forms* the pair, then the Fire it unlocks) rather than one --
    // exactly the atomic-vs-strategic-turn gap the AI plan (Section 18)
    // calls out: one strategic turn can be several atomic actions. A
    // single canonical history record should still capture both actions.
    let base = load_named("fire_basic").expect("built-in fire_basic scenario");
    let approach_sq = amalgam_engine::coord::DIRECTIONS
        .iter()
        .map(|&(dx, dy)| Coord::new(1, 0).offset(dx, dy))
        .find(|&c| {
            board.is_on_board(c) && c != Coord::new(0, 0) && !c.is_adjacent(Coord::new(0, 0))
        })
        .expect("at least one on-board, pair-forming approach square exists");
    println!("chained-elimination: second ruby approaches from {approach_sq}");
    let initial = ScenarioDocument {
        name: "elimination_win".to_owned(),
        description:
            "Square moves a second Ruby in to complete a firing pair, then fires in the same turn to eliminate Circle's only piece."
                .to_owned(),
        current_side: SideName::Square,
        square: side_map(&[("ruby", [0, 0]), ("ruby", [approach_sq.x, approach_sq.y])]),
        circle: base.circle.clone(),
    };
    let mut state = initial
        .to_game_state_with_rules(&board, &rules)
        .expect("valid chained-elimination initial position");
    let form_pair = turn::Action::Move {
        from: approach_sq,
        to: Coord::new(1, 0),
    };
    turn::apply_action(&mut state, &rules, &board, Side::Square, form_pair)
        .expect("moving the second ruby into place is legal");
    assert_eq!(
        state.turn().stage,
        amalgam_engine::TurnStage::PostPrimary,
        "forming a fresh firing pair must keep the turn open for the follow-up fire"
    );
    let actions = turn::legal_actions(&state, &rules, &board, Side::Square);
    let fire = actions
        .iter()
        .find(|a| matches!(a, turn::Action::Fire(opt) if opt.target == Coord::new(3, 0)))
        .cloned()
        .expect("firing at the lone circle pearl must be legal immediately after forming the pair");
    turn::apply_action(&mut state, &rules, &board, Side::Square, fire).expect("legal fire applies");
    assert_eq!(
        state.phase(),
        Phase::GameOver,
        "elimination fixture must end the game"
    );
    assert_eq!(
        state.last_win().map(|w| (w.winner, w.method)),
        Some((Side::Square, WinMethod::Elimination)),
        "elimination fixture must record an Elimination win for square"
    );
    let history = format_history_since(&state, 0);
    assert_eq!(
        history.len(),
        1,
        "both chained atomic actions must format as a single canonical turn record"
    );
    assert_eq!(
        state.history().len(),
        2,
        "the single record above must still represent two distinct atomic actions"
    );
    println!("elimination-win history: {history:?}");
    let saved = SavedGame::new(initial, history, &rules, &state);
    fs::write(
        dir.join("elimination_win.json"),
        saved.to_json_pretty().unwrap(),
    )
    .unwrap();

    // --- Fixture 3: realistic mid-game save point ---------------------
    // Plays a handful of real opening half-moves from the standard
    // position (deterministically picking the first sorted legal action
    // each time -- the moves themselves aren't meant to be "good", only
    // real and engine-legal) and saves through the actual production
    // `saved_game_from_state` path, `require_save_point` included.
    let initial = load_named("standard").expect("built-in standard scenario");
    let mut state = initial
        .to_game_state_with_rules(&board, &rules)
        .expect("valid standard initial position");
    for _ in 0..4 {
        let side = state.current_side();
        let actions = turn::legal_actions(&state, &rules, &board, side);
        let chosen = actions
            .first()
            .cloned()
            .expect("standard opening has legal actions");
        turn::apply_action(&mut state, &rules, &board, side, chosen).expect("legal action applies");
    }
    assert_eq!(state.phase(), Phase::Playing);
    assert_eq!(state.turn().stage, amalgam_engine::TurnStage::Start);
    let saved = saved_game_from_state(&state, &rules, initial, 0)
        .expect("state is at a genuine save point");
    println!("midgame history: {:?}", saved.history);
    fs::write(
        dir.join("midgame_save.json"),
        saved.to_json_pretty().unwrap(),
    )
    .unwrap();

    println!("wrote 3 fixtures to saved_games/");
}
