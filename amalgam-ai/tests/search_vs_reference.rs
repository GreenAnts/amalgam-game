//! The production search checked against the independent reference minimax.
//!
//! This is the correctness test of the Gate 3 search (plan Section 25, Stage B:
//! it "agrees with the reference on shallow test positions"). The reference
//! (`common/reference.rs`) walks the game a whole turn at a time over cloned
//! `GameState`s and the engine's own `apply_action`/`legal_actions`; the search
//! walks it one atomic action at a time over a `SearchPosition` with `apply` and
//! `undo`, counting depth by noticing the side to move change. They share the
//! engine, the evaluator and the score convention, and nothing of how a tree is
//! walked, so agreement is evidence about the walk.
//!
//! For every position and depth:
//!
//! * with pruning **off**, the search must reproduce the reference's value, its
//!   choice of action -- the *first* best action in the engine's order -- and its
//!   *tree*: the counts of atomic actions, completed turns, terminal positions,
//!   horizon leaves and positions with no action must all be equal. That pins the
//!   walk itself (a turn costs one level of depth however many actions it takes;
//!   a result is scored before the horizon can hide it; a same-side continuation
//!   is neither a level nor a perspective change) apart from the pruning;
//! * with **alpha-beta**, both in the engine's order and ordered by killers and
//!   history ([`MoveOrder`]), with no transposition table, with one, and with one
//!   so small that its entries keep replacing one another ([`TableSize`]), the
//!   value and the chosen action must be the same, and the tree no larger --
//!   smaller exactly when a cutoff or an answer from the table was counted;
//! * either way the root must come back as it went in.
//!
//! The corpora are described in `common/corpus.rs`; each test here asserts that
//! its corpus really reached what it is meant to exercise (wins, losses, roots in
//! the middle of a turn, multi-action turns, cutoffs, positions with nothing to
//! do, positions met twice), so that a corpus that stops doing so fails instead
//! of passing vacuously.

mod common;

use amalgam_ai::{
    search, BasicEvaluator, Depth, Evaluator, MoveOrder, ScoreKind, SearchConfig, SearchResult,
    SearchStats, TableSize,
};
use amalgam_engine::{Action, Board, GameState, Rules, SearchPosition, Side, TurnStage};

use common::corpus::{all_coords, mid_turn_states, playout, random_position, scenario_states};
use common::reference::{minimax, Counts, Outcome};
use common::rng::Rng;
use common::{describe, evaluator_for, positions, PieceCount};

/// What a run of comparisons actually reached.
#[derive(Debug, Default)]
struct Coverage {
    comparisons: u64,
    wins: u64,
    losses: u64,
    heuristic: u64,
    post_primary_roots: u64,
    post_launch_roots: u64,
    /// Trees in which some turn took more than one atomic action.
    multi_action_turns: u64,
    /// Trees (of depth two or more) in which alpha-beta cut something off.
    trees_with_cutoffs: u64,
    nodes_unpruned: u64,
    /// Alpha-beta in the engine's order, and with move ordering.
    nodes_pruned: u64,
    nodes_ordered: u64,
    /// Trees that ordering made a different size.
    trees_reordered: u64,
    /// Alpha-beta, ordered, with a table of the default size.
    nodes_tabled: u64,
    /// Positions a table of the default size answered, in either order.
    table_hits: u64,
    /// Positions the tiny table answered.
    tiny_table_hits: u64,
    no_action_nodes: u64,
    roots_with_no_action: u64,
    roots_offering: RootKinds,
}

#[derive(Debug, Default)]
struct RootKinds {
    moves: u64,
    swaps: u64,
    launches: u64,
    fires: u64,
    waves: u64,
    saps: u64,
    end_turns: u64,
}

impl Coverage {
    fn note_root_actions(&mut self, actions: &[Action]) {
        let kinds = &mut self.roots_offering;
        let has = |f: fn(&Action) -> bool| actions.iter().any(f);
        kinds.moves += has(|a| matches!(a, Action::Move { .. })) as u64;
        kinds.swaps += has(|a| matches!(a, Action::Swap(_))) as u64;
        kinds.launches += has(|a| matches!(a, Action::Launch { .. })) as u64;
        kinds.fires += has(|a| matches!(a, Action::Fire(_))) as u64;
        kinds.waves += has(|a| matches!(a, Action::Wave(_))) as u64;
        kinds.saps += has(|a| matches!(a, Action::Sap(_))) as u64;
        kinds.end_turns += has(|a| matches!(a, Action::EndTurn)) as u64;
    }
}

fn counts_of(stats: &SearchStats) -> Counts {
    Counts {
        atomic_actions: stats.atomic_actions,
        completed_turns: stats.completed_turns,
        terminal_nodes: stats.terminal_nodes,
        horizon_leaves: stats.horizon_leaves,
        no_action_nodes: stats.no_action_nodes,
    }
}

/// A position with no history, for the reference: the search drops it anyway
/// (`SearchPosition` copies a root without it) and a long playout's history
/// would only slow every clone down.
fn history_free(state: &GameState, rules: &Rules, board: &Board) -> GameState {
    SearchPosition::new(state, rules, board)
        .expect("a playing position")
        .to_game_state()
}

/// What alpha-beta must share with the reference whatever its order: the value,
/// the action, and a tree no larger than the unpruned one.
fn check_alpha_beta(
    found: &SearchResult,
    unpruned_nodes: u64,
    oracle: &Outcome,
    context: &dyn Fn() -> String,
) {
    assert_eq!(
        found.score,
        oracle.score,
        "value with alpha-beta; {}",
        context()
    );
    assert_eq!(
        found.best_action,
        oracle.best_action,
        "action with alpha-beta; {}",
        context()
    );
    assert!(
        found.stats.nodes <= unpruned_nodes,
        "alpha-beta visited more positions ({}) than none ({unpruned_nodes}); {}",
        found.stats.nodes,
        context()
    );
    assert_eq!(
        found.stats.atomic_actions,
        found.stats.nodes - 1,
        "{}",
        context()
    );
    // A cutoff is counted only where it leaves something out, and what cutoffs
    // and the table's answers leave out is the only way the tree can shrink.
    assert_eq!(
        found.stats.cutoffs > 0 || found.stats.table_hits > 0,
        found.stats.nodes < unpruned_nodes,
        "cutoffs {} and table hits {} but {} nodes against {unpruned_nodes} unpruned; {}",
        found.stats.cutoffs,
        found.stats.table_hits,
        found.stats.nodes,
        context()
    );

    // The chosen action is the best the reference knows of, and legal.
    if let Some(chosen) = &found.best_action {
        let value = oracle
            .root_values
            .iter()
            .find(|(action, _)| action == chosen)
            .map(|(_, value)| *value)
            .unwrap_or_else(|| panic!("the chosen action is not legal; {}", context()));
        assert_eq!(value, oracle.score, "{}", context());
    }
}

/// Compare the production search with the reference on `state` at `depth`.
fn compare(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    depth: u32,
    coverage: &mut Coverage,
) {
    let state = history_free(state, rules, board);
    let context = || format!("depth {depth}: {}", describe(&state));
    let turns = Depth::new(depth).expect("a depth of at least one turn");

    let oracle = minimax(&state, rules, board, evaluator, depth);

    let mut position = SearchPosition::new(&state, rules, board).expect("a playing position");
    let key_before = position.key();
    let pieces_before = position.to_game_state();

    // Pruning off: the same value, the same action and the same tree.
    let plain = search(&mut position, evaluator, SearchConfig::unpruned(turns)).unwrap();
    assert_eq!(
        plain.score,
        oracle.score,
        "value without pruning; {}",
        context()
    );
    assert_eq!(
        plain.best_action,
        oracle.best_action,
        "action without pruning; {}",
        context()
    );
    assert_eq!(
        counts_of(&plain.stats),
        oracle.counts,
        "the tree walked without pruning; {}",
        context()
    );
    assert_eq!(plain.stats.nodes, oracle.counts.nodes(), "{}", context());
    assert_eq!(plain.stats.cutoffs, 0, "{}", context());
    assert_eq!(
        plain.stats.atomic_actions,
        plain.stats.nodes - 1,
        "{}",
        context()
    );

    // Alpha-beta, in either order, with and without a table: the same value and
    // the same action, in no more nodes.
    let tabled = SearchConfig::new(turns);
    let tabled_in_engine_order = SearchConfig {
        order: MoveOrder::Canonical,
        ..tabled
    };
    let [pruned, ordered, in_order_table, with_table, with_tiny_table] = [
        SearchConfig {
            table: TableSize::Off,
            ..tabled_in_engine_order
        },
        SearchConfig {
            table: TableSize::Off,
            ..tabled
        },
        tabled_in_engine_order,
        tabled,
        SearchConfig {
            table: TableSize::Log2(2),
            ..tabled
        },
    ]
    .map(|config| {
        let found = search(&mut position, evaluator, config).unwrap();
        check_alpha_beta(&found, plain.stats.nodes, &oracle, &|| {
            format!("{config:?}; {}", context())
        });
        if config.table == TableSize::Off {
            let stats = found.stats;
            assert_eq!(
                (stats.table_probes, stats.table_hits, stats.table_stores),
                (0, 0, 0),
                "{}",
                context()
            );
        }
        found
    });

    // The root is exactly as it was.
    assert_eq!(position.depth(), 0, "{}", context());
    assert_eq!(position.key(), key_before, "{}", context());
    assert_eq!(position.recompute_key(), key_before, "{}", context());
    assert_eq!(
        history_free(&position.to_game_state(), rules, board).position_hash(),
        history_free(&pieces_before, rules, board).position_hash(),
        "{}",
        context()
    );

    // What this comparison reached.
    coverage.comparisons += 1;
    match oracle.score.kind() {
        ScoreKind::Win { .. } => coverage.wins += 1,
        ScoreKind::Loss { .. } => coverage.losses += 1,
        ScoreKind::Heuristic(_) => coverage.heuristic += 1,
    }
    match state.turn().stage {
        TurnStage::Start => {}
        TurnStage::PostPrimary => coverage.post_primary_roots += 1,
        TurnStage::PostLaunch => coverage.post_launch_roots += 1,
    }
    let continuations =
        plain.stats.atomic_actions - plain.stats.completed_turns - plain.stats.terminal_nodes;
    if continuations > 0 {
        coverage.multi_action_turns += 1;
    }
    if depth >= 2 && pruned.stats.cutoffs > 0 {
        coverage.trees_with_cutoffs += 1;
    }
    coverage.nodes_unpruned += plain.stats.nodes;
    coverage.nodes_pruned += pruned.stats.nodes;
    coverage.nodes_ordered += ordered.stats.nodes;
    coverage.trees_reordered += (ordered.stats.nodes != pruned.stats.nodes) as u64;
    coverage.nodes_tabled += with_table.stats.nodes;
    coverage.table_hits += in_order_table.stats.table_hits + with_table.stats.table_hits;
    coverage.tiny_table_hits += with_tiny_table.stats.table_hits;
    coverage.no_action_nodes += plain.stats.no_action_nodes;
    if oracle.best_action.is_none() {
        coverage.roots_with_no_action += 1;
    }
    let root_actions: Vec<Action> = oracle.root_values.iter().map(|(a, _)| a.clone()).collect();
    coverage.note_root_actions(&root_actions);
}

/// The positions worked out by hand in `reference_oracle.rs`, at every depth
/// that is cheap for them.
#[test]
fn the_search_agrees_with_the_reference_on_the_hand_worked_positions() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut coverage = Coverage::default();
    let positions: Vec<(&str, GameState)> = vec![
        ("goal step", positions::step_onto_goal(&board, Side::Square)),
        (
            "goal step, Circle",
            positions::step_onto_goal(&board, Side::Circle),
        ),
        (
            "lost race",
            positions::unstoppable_loss(&board, Side::Square),
        ),
        ("two-action turn", positions::two_action_turn(&board)),
        (
            "two-action turn, no win",
            positions::two_action_turn_without_a_win(&board),
        ),
        ("three-action turn", positions::three_action_turn(&board)),
        ("recapture", positions::recapture(&board)),
        (
            "stuck Ruby, Square",
            positions::stuck_ruby(&board, Side::Square),
        ),
        (
            "stuck Ruby, Circle",
            positions::stuck_ruby(&board, Side::Circle),
        ),
    ];
    for (index, (name, state)) in positions.iter().enumerate() {
        for depth in 1..=3 {
            for which in 0..2 {
                let evaluator = evaluator_for(index + which);
                compare(
                    state,
                    &rules,
                    &board,
                    evaluator.as_ref(),
                    depth,
                    &mut coverage,
                );
            }
        }
        eprintln!("{name}: ok");
    }
    eprintln!("{coverage:#?}");
    assert!(coverage.wins > 0 && coverage.losses > 0 && coverage.heuristic > 0);
    assert!(coverage.multi_action_turns > 0);
    assert!(coverage.trees_with_cutoffs > 0);
    assert!(
        coverage.no_action_nodes > 0,
        "a position with nothing to do mid-tree"
    );
    assert!(
        coverage.roots_with_no_action > 0,
        "a root with nothing to do"
    );
}

/// Dense random clusters, where the adjacency-driven rules -- passive
/// eliminations, abilities, wins -- are the norm.
#[test]
fn the_search_agrees_with_the_reference_on_random_positions() {
    let rules = Rules::standard();
    let board = Board::standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0001);
    let mut coverage = Coverage::default();

    // Depth one on busy positions, two on sparse ones, three on tiny ones.
    let plan: [(usize, std::ops::RangeInclusive<usize>, i32, u32); 4] = [
        (400, 2..=10, 3, 1),
        (150, 2..=6, 2, 2),
        (40, 1..=4, 2, 3),
        (10, 1..=2, 2, 4),
    ];
    for (count, pieces, radius, depth) in plan {
        for index in 0..count {
            let state = random_position(&mut rng, &board, &coords, pieces.clone(), radius);
            let evaluator = evaluator_for(index);
            compare(
                &state,
                &rules,
                &board,
                evaluator.as_ref(),
                depth,
                &mut coverage,
            );
        }
    }
    eprintln!("{coverage:#?}");
    assert!(
        coverage.wins > 0,
        "no random position had a forced win in view"
    );
    assert!(
        coverage.losses > 0,
        "no random position had a forced loss in view"
    );
    assert!(coverage.heuristic > 0);
    assert!(
        coverage.multi_action_turns > 0,
        "no turn ever took two actions"
    );
    assert!(
        coverage.trees_with_cutoffs > 0,
        "alpha-beta never cut anything"
    );
    assert!(coverage.nodes_pruned < coverage.nodes_unpruned);
    assert!(coverage.trees_reordered > 0, "ordering never took effect");
    assert!(coverage.nodes_ordered < coverage.nodes_pruned);
    assert!(coverage.table_hits > 0, "no table ever answered");
}

/// The hand-authored scenario fixtures, each isolating one rule, and what
/// ability-biased play reaches from them -- positions in the middle of a turn
/// among them, which a start-of-turn fixture never is.
#[test]
fn the_search_agrees_with_the_reference_on_scenarios_and_their_playouts() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut rng = Rng::new(0x005E_A2C4_0002);
    let mut coverage = Coverage::default();

    for (name, start) in scenario_states(&rules, &board) {
        // The opening is large; one turn of it is plenty for a reference that
        // clones at every node.
        let depths: &[u32] = if name == "standard" { &[1] } else { &[1, 2] };
        for &depth in depths {
            compare(
                &start,
                &rules,
                &board,
                &BasicEvaluator::default(),
                depth,
                &mut coverage,
            );
        }
        for state in playout(&start, &rules, &board, &mut rng, 12) {
            compare(&state, &rules, &board, &PieceCount, 1, &mut coverage);
        }
    }
    eprintln!("{coverage:#?}");
    assert!(
        coverage.post_primary_roots > 0,
        "no root was in the middle of a turn"
    );
    assert!(coverage.multi_action_turns > 0);
    let kinds = &coverage.roots_offering;
    assert!(kinds.moves > 0 && kinds.end_turns > 0);
    assert!(kinds.fires > 0 && kinds.launches > 0 && kinds.waves > 0 && kinds.saps > 0);
    assert!(kinds.swaps > 0);
}

/// The longest turn there is -- a Move, a Launch, then an ability -- asked about
/// from each of its three stages: from the start of the turn, and from the middle
/// of it after the Move (`PostPrimary`) and after the Launch (`PostLaunch`). A
/// dense random position almost never leaves a Launch with an ability still to
/// come, so this is where the last stage is guaranteed to be searched.
///
/// The win is within the root's own turn, so every one of these is a forced win
/// at depth one and stays one deeper down: the opponent never gets to move.
#[test]
fn the_search_agrees_with_the_reference_at_every_stage_of_a_three_action_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let start = positions::three_action_turn(&board);

    let mut roots = vec![start.clone()];
    roots.extend(mid_turn_states(&start, &rules, &board, 3));
    let stages: Vec<TurnStage> = roots.iter().map(|root| root.turn().stage).collect();
    assert_eq!(
        stages,
        [
            TurnStage::Start,
            TurnStage::PostPrimary,
            TurnStage::PostLaunch
        ]
    );

    let mut coverage = Coverage::default();
    for (index, root) in roots.iter().enumerate() {
        for depth in 1..=3 {
            for which in 0..2 {
                let evaluator = evaluator_for(index + which);
                compare(
                    root,
                    &rules,
                    &board,
                    evaluator.as_ref(),
                    depth,
                    &mut coverage,
                );
            }
        }
    }
    eprintln!("{coverage:#?}");
    // Three roots, three depths, two evaluators.
    assert_eq!(coverage.comparisons, 18);
    assert_eq!(coverage.wins, 18, "every stage of the turn is a won one");
    assert_eq!(coverage.post_primary_roots, 6);
    assert_eq!(coverage.post_launch_roots, 6);
    assert!(coverage.multi_action_turns > 0);
}

/// Roots in the middle of a turn, asked for directly: from dense random
/// positions, every position a first action (and a second, and a third) of the
/// side to move leaves it in with the turn still its own -- a Move or a Swap
/// with an ability still to come, a Launch with one still to come.
#[test]
fn the_search_agrees_with_the_reference_from_the_middle_of_a_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0003);
    let mut coverage = Coverage::default();

    let mut index = 0;
    for _ in 0..200 {
        let start = random_position(&mut rng, &board, &coords, 3..=9, 3);
        let mids = mid_turn_states(&start, &rules, &board, 3);
        // A bounded, spread-out share of a rich position's mid-turn states.
        let stride = (mids.len() / 6).max(1);
        for state in mids.iter().step_by(stride).take(6) {
            let evaluator = evaluator_for(index);
            let depth = if index % 5 == 0 { 2 } else { 1 };
            compare(
                state,
                &rules,
                &board,
                evaluator.as_ref(),
                depth,
                &mut coverage,
            );
            index += 1;
        }
    }
    eprintln!("{coverage:#?}");
    assert!(
        coverage.post_primary_roots >= 100,
        "too few roots in the middle of a turn: {}",
        coverage.post_primary_roots
    );
    assert!(coverage.multi_action_turns > 0);
    assert!(coverage.wins > 0 && coverage.heuristic > 0);
    assert!(
        coverage.roots_offering.end_turns > 0,
        "a mid-turn root always offers EndTurn"
    );
}
