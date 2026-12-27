use amalgam_engine::{Board, Rules};
use amalgam_scenarios::load_named;
use amalgam_sim::{run_match, MatchConfig, RandomPlayer};
use std::collections::HashSet;

fn standard_state(board: &Board, rules: &Rules) -> amalgam_engine::GameState {
    load_named("standard")
        .unwrap()
        .to_game_state_with_rules(board, rules)
        .unwrap()
}

#[test]
fn same_seed_pair_reproduces_the_same_game_byte_for_byte() {
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = standard_state(&board, &rules);
    let config = MatchConfig {
        max_atomic_actions: 2_000,
        record_history: true,
    };

    let play = |seed_square: u64, seed_circle: u64| {
        let mut square = RandomPlayer::new(seed_square);
        let mut circle = RandomPlayer::new(seed_circle);
        run_match(
            &board,
            &rules,
            initial.clone(),
            &mut square,
            &mut circle,
            &config,
        )
        .unwrap()
    };

    let first = play(42, 1337);
    let second = play(42, 1337);

    // Compare specific fields deliberately, not the whole `MatchResult`:
    // `duration` is wall-clock and will differ between runs even when
    // everything about the *game* is identical, so a blanket
    // `assert_eq!(first, second)` would be both wrong to write (it
    // couldn't derive PartialEq meaningfully) and wrong to want.
    assert_eq!(first.outcome, second.outcome);
    assert_eq!(first.atomic_actions_played, second.atomic_actions_played);
    assert_eq!(first.rounds_advanced, second.rounds_advanced);
    assert_eq!(
        first.final_state.position_hash(),
        second.final_state.position_hash()
    );
    assert_eq!(first.history, second.history);
}

#[test]
fn different_seed_pairs_do_not_all_collapse_to_the_same_game() {
    // "Do not all collapse" rather than "every pair differs from every
    // other pair": nothing rules out two different seed pairs
    // coincidentally producing the same short game, so this checks that a
    // small spread of seeds produces more than one distinct outcome, not
    // that every pairwise comparison must differ.
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = standard_state(&board, &rules);
    let config = MatchConfig {
        max_atomic_actions: 2_000,
        record_history: false,
    };

    let hashes: HashSet<u64> = (0..5u64)
        .map(|seed| {
            let mut square = RandomPlayer::new(seed);
            let mut circle = RandomPlayer::new(seed + 1_000);
            run_match(
                &board,
                &rules,
                initial.clone(),
                &mut square,
                &mut circle,
                &config,
            )
            .unwrap()
            .final_state
            .position_hash()
        })
        .collect();

    assert!(
        hashes.len() > 1,
        "5 different seed pairs all produced the exact same final position -- \
         suspiciously deterministic for RandomPlayer, check the seed derivation"
    );
}
