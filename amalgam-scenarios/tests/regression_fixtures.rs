//! Regression coverage for the committed saved-game corpus: `SavedGame`
//! and its replay/integrity checks exercised against saved-game *files*
//! (`saved_games/*.json`), the way `scenarios/*.json` already stands in as
//! regression fixtures for positions, rather than only against games that
//! a unit test builds and immediately replays in the same process.
//!
//! See `examples/gen_fixtures.rs` for how `saved_games/*.json` was
//! produced -- driven by the real engine (`turn::legal_actions` /
//! `turn::apply_action`), not hand-typed notation.

use amalgam_engine::{Board, Phase, Rules, Side, TurnStage, WinMethod};
use amalgam_scenarios::{builtin_saved_game_names, load_saved_game_named};

#[test]
fn every_builtin_saved_game_replays_and_matches_its_recorded_identity() {
    let board = Board::standard();
    let rules = Rules::standard();
    for name in builtin_saved_game_names() {
        let saved = load_saved_game_named(name)
            .unwrap_or_else(|err| panic!("{name}: failed to load fixture: {err}"));
        // `to_game_state` is the actual regression check: it replays
        // `history` through the same notation/turn machinery normal play
        // uses, and hard-fails on a rules-ID or hash mismatch (see
        // `SavedGame::to_game_state`'s doc comment). If a future engine or
        // notation change ever silently altered replay behavior for any of
        // these positions, this is what would catch it.
        saved
            .to_game_state(&board, &rules)
            .unwrap_or_else(|err| panic!("{name}: failed to replay: {err}"));
    }
}

#[test]
fn builtin_saved_game_names_all_have_a_backing_file() {
    // Cheap guard against the two lists (the name list and the files on
    // disk) drifting apart silently -- `load_saved_game_named` above
    // already exercises this indirectly, but a missing/renamed file
    // should fail with an obvious message here, not a confusing one in
    // whichever test happened to run first.
    for name in builtin_saved_game_names() {
        assert!(
            load_saved_game_named(name).is_ok(),
            "{name} is listed in builtin_saved_game_names but has no loadable fixture file"
        );
    }
}

#[test]
fn goal_win_fixture_ends_with_circle_reaching_the_goal() {
    let board = Board::standard();
    let rules = Rules::standard();
    let saved = load_saved_game_named("goal_win").unwrap();
    let state = saved.to_game_state(&board, &rules).unwrap();

    assert_eq!(state.phase(), Phase::GameOver);
    let win = state
        .last_win()
        .expect("goal_win fixture must record a win");
    assert_eq!(win.winner, Side::Circle);
    assert_eq!(win.method, WinMethod::ReachedGoal);
}

#[test]
fn elimination_win_fixture_chains_a_move_and_a_fire_in_one_turn_record() {
    let board = Board::standard();
    let rules = Rules::standard();
    let saved = load_saved_game_named("elimination_win").unwrap();

    // One canonical turn record...
    assert_eq!(
        saved.history.len(),
        1,
        "this fixture exists specifically to cover a chained turn recorded as one record"
    );
    let state = saved.to_game_state(&board, &rules).unwrap();

    // ...covering two distinct atomic actions (the pair-forming move, then
    // the fire it unlocks) -- the exact atomic-vs-strategic-turn
    // distinction the AI plan (Section 18) calls out: one strategic turn
    // can be several atomic actions, and this fixture is a real one.
    assert_eq!(state.history().len(), 2);

    assert_eq!(state.phase(), Phase::GameOver);
    let win = state
        .last_win()
        .expect("elimination_win fixture must record a win");
    assert_eq!(win.winner, Side::Square);
    assert_eq!(win.method, WinMethod::Elimination);
}

#[test]
fn midgame_save_fixture_is_a_genuine_mid_game_decision_point() {
    let board = Board::standard();
    let rules = Rules::standard();
    let saved = load_saved_game_named("midgame_save").unwrap();
    let state = saved.to_game_state(&board, &rules).unwrap();

    // A real save point (see `require_save_point`), not a contrived one:
    // this fixture was written via the same `saved_game_from_state` path
    // the CLI's `:savegame` command uses, not the raw `SavedGame::new`
    // constructor the other two fixtures above use (which is correct for
    // them precisely because a finished game is *not* a save point).
    assert_eq!(state.phase(), Phase::Playing);
    assert_eq!(state.turn().stage, TurnStage::Start);
    assert_eq!(state.current_side(), Side::Square);
    assert_eq!(saved.history.len(), 4);
}

#[test]
fn partial_replay_is_a_true_prefix_of_full_replay() {
    // Replay has two jobs: "deterministic reconstruction" and
    // "turn/action inspection". The tests above only exercise the first
    // (`to_game_state`, full history); this exercises the second
    // (`to_game_state_at`, the CLI's `:replay`/`:checkout` path) against a
    // committed fixture instead of only an in-memory one.
    let board = Board::standard();
    let rules = Rules::standard();
    let saved = load_saved_game_named("midgame_save").unwrap();

    let halfway = saved.to_game_state_at(&board, &rules, 2).unwrap();
    assert_eq!(halfway.history().len(), 2);
    assert_eq!(halfway.current_side(), Side::Square);

    let full = saved.to_game_state(&board, &rules).unwrap();
    assert_eq!(full.history().len(), saved.history.len());
}
