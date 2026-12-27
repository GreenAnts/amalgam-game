//! Simulation-layer throughput, one level above `engine_throughput.rs`:
//! the cost of `run_match`/`run_batch` themselves, not just the engine
//! calls underneath them. This is the "bulk simulation" half of having
//! representative performance benchmarks, and the future self-play work
//! (plan Section 28) will want to know these numbers before scaling
//! batch sizes up -- run with
//! `cargo bench -p amalgam-sim --bench simulation_throughput`.

use amalgam_engine::{Board, GameState, Rules};
use amalgam_scenarios::load_named;
use amalgam_sim::{run_batch, run_match, MatchConfig, RandomPlayer};
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn standard_state(board: &Board, rules: &Rules) -> GameState {
    load_named("standard")
        .expect("built-in standard scenario")
        .to_game_state_with_rules(board, rules)
        .expect("valid standard position")
}

fn single_random_vs_random_match(c: &mut Criterion) {
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = standard_state(&board, &rules);
    // 6_000 (MatchConfig::default()'s own figure, spelled out explicitly
    // here so this benchmark's cost stays legible on its own without
    // having to cross-reference the default): comfortably above the
    // ~2,100-5,200 range observed for real decisive random-vs-random
    // games from this opening (see MatchConfig's doc comment), so most
    // iterations measure a genuine complete game, not a run cut short by
    // the safety limit.
    let config = MatchConfig {
        max_atomic_actions: 6_000,
        record_history: false,
    };

    c.bench_function("run_match/single_random_vs_random_game", |b| {
        b.iter(|| {
            let mut square = RandomPlayer::new(1);
            let mut circle = RandomPlayer::new(2);
            run_match(
                black_box(&board),
                black_box(&rules),
                initial.clone(),
                &mut square,
                &mut circle,
                black_box(&config),
            )
            .unwrap()
        })
    });
}

fn batch_of_10_random_vs_random_games(c: &mut Criterion) {
    let board = Board::standard();
    let rules = Rules::standard();
    let initial = standard_state(&board, &rules);
    let config = MatchConfig {
        max_atomic_actions: 6_000,
        record_history: false,
    };

    c.bench_function("run_batch/10_random_vs_random_games", |b| {
        b.iter(|| {
            run_batch(
                black_box(&board),
                black_box(&rules),
                black_box(&initial),
                10,
                42,
                black_box(&config),
            )
            .unwrap()
        })
    });
}

criterion_group!(
    benches,
    single_random_vs_random_match,
    batch_of_10_random_vs_random_games
);
criterion_main!(benches);
