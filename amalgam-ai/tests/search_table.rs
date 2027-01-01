//! The transposition table, on positions where lines of play often meet: a
//! search with a table of any size must answer as one without does, and as the
//! reference does (`common/reference.rs`). What the entries themselves say is
//! checked one by one inside the crate (`src/search/table_audit.rs`).

mod common;

use amalgam_ai::{
    search, search_iterative, Budget, Depth, Evaluator, SearchConfig, SearchResult, TableSize,
};
use amalgam_engine::Side::Square;
use amalgam_engine::{Board, GameState, Rules, SearchPosition};

use common::corpus::{all_coords, random_position};
use common::reference::minimax;
use common::rng::Rng;
use common::{describe, entries, evaluator_for, positions, shuffled, PieceCount};

/// Deep enough for two turns a side, where the same moves taken in the other
/// order reach the same position.
const DEPTH: u32 = 4;

fn config(depth: u32, table: TableSize) -> SearchConfig {
    SearchConfig {
        table,
        ..SearchConfig::new(Depth::new(depth).expect("at least one turn"))
    }
}

fn run(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    config: SearchConfig,
) -> SearchResult {
    let mut position = SearchPosition::new(state, rules, board).expect("a position being played");
    search(&mut position, evaluator, config).expect("being played")
}

/// A few pieces close together, so that captures are common.
fn clusters(board: &Board, seed: u64, count: usize) -> Vec<GameState> {
    let coords = all_coords();
    let mut rng = Rng::new(seed);
    (0..count)
        .map(|_| random_position(&mut rng, board, &coords, 2..=4, 2))
        .collect()
}

#[test]
fn a_table_changes_the_work_and_never_the_answer_where_lines_meet() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut cases = vec![
        positions::recapture(&board),
        positions::two_action_turn(&board),
        positions::stuck_ruby(&board, Square),
    ];
    cases.extend(clusters(&board, 0x7AB1E, 48));

    let (mut without, mut with) = (0, 0);
    let (mut answered, mut answered_by_the_tiny_table) = (0, 0);
    let mut decided = 0;
    for (index, state) in cases.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let oracle = minimax(state, &rules, &board, evaluator.as_ref(), DEPTH);
        let [off, on, tiny, single] = [
            TableSize::Off,
            TableSize::default(),
            TableSize::Log2(4),
            TableSize::Log2(0),
        ]
        .map(|table| {
            let found = run(
                state,
                &rules,
                &board,
                evaluator.as_ref(),
                config(DEPTH, table),
            );
            assert_eq!(
                (found.score, &found.best_action),
                (oracle.score, &oracle.best_action),
                "{table:?}; {}",
                describe(state)
            );
            found.stats
        });
        without += off.nodes;
        with += on.nodes;
        answered += on.table_hits;
        answered_by_the_tiny_table += tiny.table_hits + single.table_hits;
        decided += u32::from(oracle.score.is_terminal());

        // And each depth of an iterative search, which keeps one table.
        let mut position = SearchPosition::new(state, &rules, &board).expect("being played");
        let found = search_iterative(
            &mut position,
            evaluator.as_ref(),
            config(DEPTH, TableSize::default()),
            Budget::default(),
        )
        .expect("being played");
        for walk in &found.iterations {
            let fixed = run(
                state,
                &rules,
                &board,
                evaluator.as_ref(),
                config(walk.depth.get(), TableSize::Off),
            );
            assert_eq!(
                (walk.result.score, &walk.result.best_action),
                (fixed.score, &fixed.best_action),
                "the walk to {}; {}",
                walk.depth.get(),
                describe(state)
            );
        }
    }
    eprintln!(
        "nodes {without} without a table, {with} with; answered {answered} \
         ({answered_by_the_tiny_table} by the tiny tables); {decided} decided"
    );
    assert!(answered > 1_000, "the table hardly ever answered");
    assert!(
        answered_by_the_tiny_table > 0,
        "the tiny tables never answered"
    );
    assert!(with < without, "the table saved nothing");
    assert!(decided > 0, "no position had a forced result");
}

#[test]
fn the_table_is_asked_only_about_positions_below_the_root_with_turns_left() {
    let rules = Rules::standard();
    let board = Board::standard();
    // Eight steps, each ending the turn, one of them onto the goal.
    let state = positions::step_onto_goal(&board, Square);
    let counted = |depth| {
        let stats = run(
            &state,
            &rules,
            &board,
            &PieceCount,
            config(depth, TableSize::default()),
        )
        .stats;
        (stats.table_probes, stats.table_hits, stats.table_stores)
    };
    // One turn ahead, every child is finished or at the horizon.
    assert_eq!(counted(1), (0, 0, 0));
    // Two ahead, the seven that do not win are searched, and all differ.
    assert_eq!(counted(2), (7, 0, 7));
}

#[test]
fn a_search_with_a_table_is_still_a_function_of_the_position() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut rng = Rng::new(0x0D0);
    let mut answered = 0;
    for (index, state) in clusters(&board, 0x5EED, 6).iter().enumerate() {
        let again = shuffled(&board, &entries(state), state.current_side(), &mut rng);
        let evaluator = evaluator_for(index);
        for table in [TableSize::default(), TableSize::Log2(4)] {
            let settings = config(DEPTH, table);
            let first = run(state, &rules, &board, evaluator.as_ref(), settings);
            let second = run(&again, &rules, &board, evaluator.as_ref(), settings);
            // The statistics too: what was kept and replaced is the same.
            assert_eq!(first, second, "{table:?}; {}", describe(state));
            answered += first.stats.table_hits;
        }
    }
    assert!(answered > 0, "no table ever answered");
}
