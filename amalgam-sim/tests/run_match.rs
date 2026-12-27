use amalgam_engine::{
    resign, turn, Board, Coord, GameState, Phase, Piece, PieceKind, Rules, Side, WinMethod,
    WinResult,
};
use amalgam_scenarios::{load_named, load_saved_game_named};
use amalgam_sim::{
    run_batch, run_match, FirstLegalPlayer, MatchConfig, MatchError, MatchOutcome, ScriptedPlayer,
};

#[test]
fn first_legal_vs_first_legal_from_standard_degenerately_cycles() {
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = load_named("standard")
        .unwrap()
        .to_game_state_with_rules(&board, &rules)
        .unwrap();
    let mut square = FirstLegalPlayer;
    let mut circle = FirstLegalPlayer;
    // Empirically, not guessed: two copies of the same "always the first
    // sorted legal action" policy fall into a short repeated-position
    // cycle almost immediately (observed: back to a prior position after
    // just 4 actions, by the 23rd action played) -- there being no
    // engine-level repetition rule, nothing stops it from cycling forever.
    // 100 gives comfortable margin above that while keeping the test fast.
    let config = MatchConfig {
        max_atomic_actions: 100,
        record_history: false,
    };

    let result = run_match(&board, &rules, initial, &mut square, &mut circle, &config).unwrap();

    // This is a real, useful thing to pin down, not a shortcoming to
    // route around: it documents that FirstLegalPlayer-vs-itself is not a
    // way to produce an interesting game (RandomPlayer is, and
    // determinism.rs exercises that instead) and gives a fast regression
    // signal if `Action`'s `Ord` impl or `turn::legal_actions`'s sort
    // ever changed enough to make this specific pairing stop cycling.
    assert_eq!(result.outcome, MatchOutcome::AtomicActionLimitReached);
    assert_eq!(result.atomic_actions_played, 100);
}

#[test]
fn scripted_player_reproduces_the_elimination_win_fixture_via_run_match() {
    // Cross-checks this crate's own match-running loop against a fixture
    // that was built a different way (amalgam-scenarios/examples/
    // gen_fixtures.rs, driving turn::apply_action directly with no
    // Player/run_match involved at all) and already committed as a
    // regression fixture. Agreement here is evidence about
    // run_match's dispatch/outcome-detection logic specifically, not
    // about the engine (which the fixture's own regression test in
    // amalgam-scenarios already covers).
    let board = Board::standard();
    let rules = Rules::standard();
    let fixture = load_saved_game_named("elimination_win").unwrap();
    let initial = fixture
        .initial
        .to_game_state_with_rules(&board, &rules)
        .unwrap();

    // Discover the exact two atomic actions the same way any Player would
    // -- by inspecting what's actually legal at each step -- rather than
    // hand-constructing an `Action` value (particularly `Action::Fire`,
    // whose `FireOption` payload isn't trivial to reconstruct by hand)
    // and risking a mismatch that would make this test check nothing real.
    let mut probe = initial.clone();
    let form_pair = turn::legal_actions(&probe, &rules, &board, Side::Square)
        .into_iter()
        .find(|a| {
            matches!(a, turn::Action::Move { from, to }
                if *from == Coord::new(2, 0) && *to == Coord::new(1, 0))
        })
        .expect("the pair-forming move must still be legal from this fixture's initial position");
    turn::apply_action(&mut probe, &rules, &board, Side::Square, form_pair.clone())
        .expect("legal move applies");
    let fire = turn::legal_actions(&probe, &rules, &board, Side::Square)
        .into_iter()
        .find(|a| matches!(a, turn::Action::Fire(opt) if opt.target == Coord::new(3, 0)))
        .expect("the winning fire must still be legal after forming the pair");

    let mut square = ScriptedPlayer::new(vec![form_pair, fire]);
    let mut circle = FirstLegalPlayer; // never actually consulted: square wins on its own first turn
    let config = MatchConfig {
        max_atomic_actions: 10,
        record_history: true,
    };

    let result = run_match(&board, &rules, initial, &mut square, &mut circle, &config).unwrap();

    assert_eq!(
        result.outcome,
        MatchOutcome::Decisive(WinResult {
            winner: Side::Square,
            method: WinMethod::Elimination,
        })
    );
    assert_eq!(
        result.final_state.position_hash(),
        fixture.final_position_hash
    );
    assert_eq!(result.history.as_deref(), Some(fixture.history.as_slice()));
}

#[test]
fn the_atomic_action_limit_actually_stops_a_match() {
    // A single atomic action cannot possibly end a fresh standard game.
    // Elimination doesn't require a named ability -- every piece resolves
    // a passive attack immediately on arrival (see `attack.rs`:
    // `resolve_attack` runs after any move, swap, or launch, not just
    // Fire/Wave/Sap), so this isn't as simple as "moves alone can't
    // eliminate anything." What actually rules out a first-move win from
    // `standard`: that attack only reaches the mover's own immediate
    // neighborhood (adjacent squares, plus golden-line-connected enemy
    // portals for a Portal specifically) as it stands at *this* moment,
    // one move in -- nowhere near the opponent's 12 non-exempt pieces at
    // once, and nowhere near walking a Void the length of the board for a
    // ReachedGoal win either. So max_atomic_actions: 1 is a clean, safe
    // way to prove the limit itself is respected, independent of what any
    // Player chooses -- but "clean" here rests on the starting layout
    // being spread out, not on some general rule that moving is passive.
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = load_named("standard")
        .unwrap()
        .to_game_state_with_rules(&board, &rules)
        .unwrap();
    let mut square = FirstLegalPlayer;
    let mut circle = FirstLegalPlayer;
    let config = MatchConfig {
        max_atomic_actions: 1,
        record_history: false,
    };

    let result = run_match(&board, &rules, initial, &mut square, &mut circle, &config).unwrap();

    assert_eq!(result.outcome, MatchOutcome::AtomicActionLimitReached);
    assert_eq!(result.atomic_actions_played, 1);
}

#[test]
fn run_match_rejects_a_state_that_is_already_over() {
    let board = Board::standard();
    let rules = Rules::standard();
    let finished = load_saved_game_named("goal_win")
        .unwrap()
        .to_game_state(&board, &rules)
        .unwrap();
    assert_eq!(finished.phase(), Phase::GameOver);

    let mut square = FirstLegalPlayer;
    let mut circle = FirstLegalPlayer;
    let config = MatchConfig::default();

    let err = run_match(&board, &rules, finished, &mut square, &mut circle, &config)
        .expect_err("a Phase::GameOver state is not a legal place to start a match");
    assert_eq!(err, MatchError::NotInPlayPhase(Phase::GameOver));
}

/// Resignation is for human players only (`AGENTS.md`, "Resignation is for
/// human players only"): a game that ended by resignation is over, so it is no
/// place to start a simulation -- one match or a batch.
#[test]
fn a_resigned_game_is_not_a_place_to_start_a_match_or_a_batch() {
    let board = Board::standard();
    let rules = Rules::standard();
    let mut game = GameState::from_position(
        &board,
        vec![
            (Coord::new(0, 0), Piece::new(PieceKind::Ruby, Side::Square)),
            (Coord::new(4, 0), Piece::new(PieceKind::Pearl, Side::Circle)),
        ],
        Side::Square,
    )
    .unwrap();
    // The same position is a fine place to start until it is resigned, so the
    // refusals below are the resignation's doing, not the fixture's.
    let mut square = FirstLegalPlayer;
    let mut circle = FirstLegalPlayer;
    let config = MatchConfig {
        max_atomic_actions: 1,
        record_history: false,
    };
    run_match(
        &board,
        &rules,
        game.clone(),
        &mut square,
        &mut circle,
        &config,
    )
    .expect("an unresigned position is a legal place to start a match");

    let win = resign(&mut game, Side::Circle).unwrap();
    assert_eq!(win.method, WinMethod::Resignation);

    let err = run_match(
        &board,
        &rules,
        game.clone(),
        &mut square,
        &mut circle,
        &config,
    )
    .expect_err("a resigned game is not a legal place to start a match");
    assert_eq!(err, MatchError::NotInPlayPhase(Phase::GameOver));

    let err = run_batch(&board, &rules, &game, 3, 7, &config)
        .expect_err("a resigned game is not a legal place to start a batch");
    assert_eq!(err, MatchError::NotInPlayPhase(Phase::GameOver));

    // The start is checked before any game is played, so asking for none does
    // not get a resigned start past it.
    let err = run_batch(&board, &rules, &game, 0, 7, &config)
        .expect_err("the start is checked even when no game is to be played");
    assert_eq!(err, MatchError::NotInPlayPhase(Phase::GameOver));
}

#[test]
fn resuming_a_state_with_prior_history_does_not_leak_it_into_match_result_history() {
    // A bot resuming a saved mid-game position is a real, expected caller
    // (self-play continuing from a human's save, for instance) -- not a
    // hypothetical. `midgame_save` already has 4 real atomic actions of
    // history before run_match ever sees it; MatchResult::history must
    // cover only what run_match itself plays from here, never those 4.
    let board = Board::standard();
    let rules = Rules::standard();
    let resumed = load_saved_game_named("midgame_save")
        .unwrap()
        .to_game_state(&board, &rules)
        .unwrap();
    assert_eq!(resumed.history().len(), 4, "fixture assumption changed");

    let mut square = FirstLegalPlayer;
    let mut circle = FirstLegalPlayer;
    let config = MatchConfig {
        max_atomic_actions: 3,
        record_history: true,
    };

    let result = run_match(&board, &rules, resumed, &mut square, &mut circle, &config).unwrap();

    assert_eq!(result.atomic_actions_played, 3);
    let history = result.history.expect("record_history was set");
    // Exactly the turns played during this call, continuing the resumed
    // game's own numbering (round 3 was already under way -- Square had
    // moved twice, Circle once, before run_match ever saw this state) --
    // not renumbered from scratch, and not 7 records (4 pre-existing +
    // 3 new): "3C" is correct here, not "4C", since the round number only
    // advances once play wraps back around to Square.
    assert_eq!(history.len(), 3);
    for record in &history {
        assert!(
            record.starts_with("3S:") || record.starts_with("3C:") || record.starts_with("4S:"),
            "unexpected record, history may have leaked pre-existing turns: {record}"
        );
    }
}
