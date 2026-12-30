//! Iterative deepening and its budgets.
//!
//! What an iterative search must answer is settled elsewhere: at every depth,
//! what the fixed-depth search answers, which `search_vs_reference.rs` holds to
//! the independent reference. These tests hold the deepening search to both, and
//! to what is its own: the root is tried out of order (the previous depth's
//! choice first), move ordering is carried from depth to depth, and a budget can
//! stop it in the middle of a walk.

mod common;

use std::time::Duration;

use amalgam_ai::{
    search, search_iterative, Budget, Depth, Evaluator, IterativeResult, MoveOrder, Score,
    ScoreKind, SearchConfig, SearchError, Stop,
};
use amalgam_engine::PieceKind::Ruby;
use amalgam_engine::Side::{Circle, Square};
use amalgam_engine::{Action, Board, Coord, GameState, Phase, Rules, SearchPosition, TurnStage};

use common::corpus::{all_coords, mid_turn_states, playout, random_position, scenario_states};
use common::reference::minimax;
use common::rng::Rng;
use common::{build, describe, entries, evaluator_for, positions, shuffled, PieceCount};

fn standard() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

fn turns(depth: u32) -> Depth {
    Depth::new(depth).expect("a depth of at least one turn")
}

fn nodes(budget: u64) -> Budget {
    Budget {
        nodes: Some(budget),
        ..Budget::default()
    }
}

fn time(budget: Duration) -> Budget {
    Budget {
        time: Some(budget),
        ..Budget::default()
    }
}

fn opening(rules: &Rules, board: &Board) -> GameState {
    scenario_states(rules, board)
        .into_iter()
        .find(|(name, _)| *name == "standard")
        .expect("there is a standard scenario")
        .1
}

/// An iterative search of `state` from a fresh root, which must come back as it
/// was.
fn deepen(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    config: SearchConfig,
    budget: Budget,
) -> IterativeResult {
    let mut position = SearchPosition::new(state, rules, board).expect("a playing position");
    let key = position.key();
    let found = search_iterative(&mut position, evaluator, config, budget)
        .expect("a playing position can be searched");
    assert_eq!(position.depth(), 0, "{}", describe(state));
    assert_eq!(position.key(), key, "{}", describe(state));
    assert_eq!(position.recompute_key(), key, "{}", describe(state));
    found
}

// ---------------------------------------------------------------------------
// Every depth against the fixed-depth search and the reference.
// ---------------------------------------------------------------------------

/// What a run of comparisons actually reached.
#[derive(Debug, Default)]
struct Coverage {
    searches: u64,
    walks: u64,
    /// Walks that chose another action than the walk before.
    changed: u64,
    /// Of those, the ones that chose an action listed before the previous
    /// walk's, although that one, tried first, was just as good. Only the tie
    /// rule at the root can choose it.
    ties_taken_earlier: u64,
    decided_early: u64,
    mid_turn_roots: u64,
    /// Nodes of the deepest walk, and of a fixed-depth search to the same depth,
    /// over the searches that got two turns deep or more.
    deepest_nodes: u64,
    fixed_nodes: u64,
}

fn check(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    depth: u32,
    coverage: &mut Coverage,
) {
    // Without history, which the reference would copy at every node.
    let state = SearchPosition::new(state, rules, board)
        .expect("a playing position")
        .to_game_state();
    let mut position = SearchPosition::new(&state, rules, board).expect("a playing position");

    for order in [MoveOrder::KillersAndHistory, MoveOrder::Canonical] {
        let config = SearchConfig {
            order,
            ..SearchConfig::new(turns(depth))
        };
        let found = deepen(&state, rules, board, evaluator, config, Budget::default());
        let context = || format!("{config:?}; {}", describe(&state));

        let mut previous: Option<Action> = None;
        let (mut walk_nodes, mut walk_cutoffs) = (0, 0);
        for (index, walk) in found.iterations.iter().enumerate() {
            assert_eq!(walk.depth, turns(index as u32 + 1), "{}", context());
            let (score, action) = (walk.result.score, &walk.result.best_action);
            let fixed = search(
                &mut position,
                evaluator,
                SearchConfig {
                    depth: walk.depth,
                    ..config
                },
            )
            .unwrap();
            assert_eq!(
                (score, action),
                (fixed.score, &fixed.best_action),
                "depth {} against the fixed-depth search; {}",
                walk.depth.get(),
                context()
            );
            assert_eq!(
                walk.result.stats.atomic_actions,
                walk.result.stats.nodes - 1,
                "{}",
                context()
            );
            walk_nodes += walk.result.stats.nodes;
            walk_cutoffs += walk.result.stats.cutoffs;

            if order == MoveOrder::KillersAndHistory {
                let oracle = minimax(&state, rules, board, evaluator, walk.depth.get());
                assert_eq!(
                    (score, action),
                    (oracle.score, &oracle.best_action),
                    "depth {} against the reference; {}",
                    walk.depth.get(),
                    context()
                );
                if let (Some(before), Some(now)) = (&previous, action) {
                    if before != now {
                        coverage.changed += 1;
                        let listed = |wanted: &Action| {
                            oracle
                                .root_values
                                .iter()
                                .enumerate()
                                .find(|(_, (action, _))| action == wanted)
                                .map(|(at, (_, value))| (at, *value))
                                .expect("a root action")
                        };
                        let ((now_at, now_value), (before_at, before_value)) =
                            (listed(now), listed(before));
                        coverage.ties_taken_earlier +=
                            u64::from(now_at < before_at && now_value == before_value);
                    }
                }
                coverage.walks += 1;
                if index + 1 == found.iterations.len() && index > 0 {
                    coverage.deepest_nodes += walk.result.stats.nodes;
                    coverage.fixed_nodes += fixed.stats.nodes;
                }
            }
            previous = action.clone();
        }
        assert_eq!(found.stats.nodes, walk_nodes, "{}", context());
        assert_eq!(found.stats.cutoffs, walk_cutoffs, "{}", context());

        let deepest = found.deepest();
        let decided = deepest.result.best_action.is_none() || deepest.result.score.is_terminal();
        if decided {
            assert_eq!(found.stopped, Stop::Decided, "{}", context());
        } else {
            assert_eq!(found.stopped, Stop::Depth, "{}", context());
            assert_eq!(deepest.depth, config.depth, "{}", context());
        }

        // Stopping early must not have missed a different outcome.
        if deepest.depth < config.depth {
            let full = search(&mut position, evaluator, config).unwrap();
            match deepest.result.score.kind() {
                ScoreKind::Win { .. } => {
                    assert!(full.score >= deepest.result.score, "{}", context())
                }
                ScoreKind::Loss { .. } => {
                    assert!(full.score <= deepest.result.score, "{}", context());
                    assert!(full.score.is_terminal(), "{}", context());
                }
                ScoreKind::Heuristic(_) => assert_eq!(full, deepest.result, "{}", context()),
            }
            coverage.decided_early += u64::from(order == MoveOrder::KillersAndHistory);
        }
    }
    coverage.searches += 1;
    coverage.mid_turn_roots += u64::from(state.turn().stage != TurnStage::Start);
}

#[test]
fn every_depth_of_an_iterative_search_answers_as_a_fixed_depth_search_does() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0030);
    let mut coverage = Coverage::default();

    let hand: [GameState; 10] = [
        positions::step_onto_goal(&board, Square),
        positions::unstoppable_loss(&board, Square),
        positions::two_action_turn(&board),
        positions::two_action_turn_without_a_win(&board),
        positions::three_action_turn(&board),
        positions::recapture(&board),
        positions::stuck_ruby(&board, Square),
        positions::stuck_ruby(&board, Circle),
        positions::slower_win_listed_first(&board),
        build(&board, &[(0, 0, Ruby, Square)], Circle),
    ];
    for (index, state) in hand.iter().enumerate() {
        check(
            state,
            &rules,
            &board,
            evaluator_for(index).as_ref(),
            3,
            &mut coverage,
        );
    }

    // Deeper where there is less on the board.
    for (count, pieces, radius, depth) in
        [(120, 2..=10, 3, 2), (60, 2..=6, 2, 3), (10, 1..=3, 2, 4)]
    {
        for index in 0..count {
            let state = random_position(&mut rng, &board, &coords, pieces.clone(), radius);
            let evaluator = evaluator_for(index);
            check(
                &state,
                &rules,
                &board,
                evaluator.as_ref(),
                depth,
                &mut coverage,
            );
        }
    }

    for (name, start) in scenario_states(&rules, &board) {
        // The opening is large for a reference that clones at every node.
        check(
            &start,
            &rules,
            &board,
            &PieceCount,
            if name == "standard" { 2 } else { 3 },
            &mut coverage,
        );
        for state in playout(&start, &rules, &board, &mut rng, 6) {
            check(&state, &rules, &board, &PieceCount, 2, &mut coverage);
        }
    }

    // Roots partway through a turn: a few from each position that has any.
    for index in 0..150 {
        let start = random_position(&mut rng, &board, &coords, 3..=9, 3);
        let mids = mid_turn_states(&start, &rules, &board, 3);
        let stride = (mids.len() / 3).max(1);
        for mid in mids.iter().step_by(stride).take(3) {
            let evaluator = evaluator_for(index);
            check(mid, &rules, &board, evaluator.as_ref(), 2, &mut coverage);
        }
    }

    eprintln!("{coverage:#?}");
    assert!(coverage.changed > 20, "{}", coverage.changed);
    assert!(
        coverage.ties_taken_earlier > 0,
        "no walk had to take a tie from the action tried first"
    );
    assert!(coverage.decided_early > 10, "{}", coverage.decided_early);
    assert!(coverage.mid_turn_roots > 20, "{}", coverage.mid_turn_roots);
    // Trying the last choice first, and remembering cutoffs, is worth nodes.
    assert!(coverage.deepest_nodes < coverage.fixed_nodes);
}

// ---------------------------------------------------------------------------
// Budgets.
// ---------------------------------------------------------------------------

#[test]
fn a_node_budget_keeps_the_deepest_walk_it_could_pay_for() {
    let (rules, board) = standard();
    let mut rng = Rng::new(0x005E_A2C4_0031);
    let mut starts = vec![
        positions::recapture(&board),
        positions::two_action_turn_without_a_win(&board),
    ];
    starts.extend(
        playout(&opening(&rules, &board), &rules, &board, &mut rng, 16)
            .into_iter()
            .step_by(5),
    );

    let mut cut_short = 0;
    for (index, state) in starts.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let config = SearchConfig::new(turns(3));
        let run = |budget| deepen(state, &rules, &board, evaluator.as_ref(), config, budget);
        let free = run(Budget::default());
        let cost: Vec<u64> = free
            .iterations
            .iter()
            .map(|walk| walk.result.stats.nodes)
            .collect();

        let mut budgets = vec![0, 1, u64::MAX];
        let mut paid = 0;
        for &walk in &cost {
            paid += walk;
            budgets.extend([paid - 1, paid, paid + 1]);
        }
        for budget in budgets {
            let found = run(nodes(budget));
            let context = || format!("budget {budget}, costs {cost:?}; {}", describe(state));
            // The walks paid for in full. The first runs whatever it costs.
            let mut total = 0;
            let affordable = cost
                .iter()
                .take_while(|&&walk| {
                    total += walk;
                    total <= budget
                })
                .count()
                .max(1);
            if affordable == cost.len() {
                assert_eq!(found, free, "{}", context());
                continue;
            }
            assert_eq!(found.stopped, Stop::Nodes, "{}", context());
            assert_eq!(
                found.iterations,
                free.iterations[..affordable],
                "{}",
                context()
            );
            // The abandoned walk spends exactly what was left, and applies an
            // action for every position it visits but its first.
            let spent = budget.max(cost[0]);
            assert_eq!(found.stats.nodes, spent, "{}", context());
            let walks = affordable as u64 + u64::from(spent > cost[..affordable].iter().sum());
            assert_eq!(
                found.stats.atomic_actions,
                found.stats.nodes - walks,
                "{}",
                context()
            );
            cut_short += 1;
        }
    }
    assert!(cut_short > 20, "{cut_short}");
}

/// A walk can be abandoned many actions below a root that is itself partway
/// through a line the caller applied. Everything it applied is undone, and the
/// caller's tokens are still good.
#[test]
fn an_abandoned_walk_hands_back_a_root_partway_through_a_line() {
    let (rules, board) = standard();
    let start = opening(&rules, &board);
    let mut position = SearchPosition::new(&start, &rules, &board).expect("a playing position");
    let root_key = position.key();

    let mut legal = Vec::new();
    position.legal_actions_into(&mut legal);
    let outer = position.apply(&legal[0]).expect("a listed action applies");
    position.legal_actions_into(&mut legal);
    let inner = position.apply(&legal[0]).expect("a listed action applies");
    let (depth, key) = (position.depth(), position.key());
    assert_eq!(depth, 2);

    let config = SearchConfig::new(turns(3));
    let free = search_iterative(&mut position, &PieceCount, config, Budget::default()).unwrap();
    let (first, second) = (
        free.iterations[0].result.stats.nodes,
        free.iterations[1].result.stats.nodes,
    );
    // Run out early, in the middle and late in the second walk.
    for extra in [1, second / 2, second - 1] {
        let found =
            search_iterative(&mut position, &PieceCount, config, nodes(first + extra)).unwrap();
        assert_eq!(found.stopped, Stop::Nodes);
        assert_eq!(found.iterations.len(), 1);
        assert_eq!(position.depth(), depth);
        assert_eq!(position.key(), key);
    }

    position.undo(inner);
    position.undo(outer);
    assert_eq!(position.key(), root_key);
}

#[test]
fn a_time_budget_of_nothing_is_the_first_walk() {
    let (rules, board) = standard();
    let state = opening(&rules, &board);
    let config = SearchConfig::new(turns(3));
    let found = deepen(
        &state,
        &rules,
        &board,
        &PieceCount,
        config,
        time(Duration::ZERO),
    );
    assert_eq!(found.stopped, Stop::Time);
    assert_eq!(found.iterations.len(), 1);
    assert_eq!(found.stats, found.deepest().result.stats);

    let mut position = SearchPosition::new(&state, &rules, &board).expect("a playing position");
    let fixed = search(&mut position, &PieceCount, SearchConfig::new(turns(1))).unwrap();
    assert_eq!(found.deepest().result, fixed);
}

/// The opening is far too big to search 64 turns deep, so this returns only if
/// the clock stops it. How deep it got is the machine's business; what it
/// answers there is not.
#[test]
fn a_time_budget_ends_a_search_no_depth_would() {
    let (rules, board) = standard();
    let state = opening(&rules, &board);
    let config = SearchConfig::new(turns(64));
    let found = deepen(
        &state,
        &rules,
        &board,
        &PieceCount,
        config,
        time(Duration::from_millis(100)),
    );
    assert_eq!(found.stopped, Stop::Time);

    let deepest = found.deepest();
    let mut position = SearchPosition::new(&state, &rules, &board).expect("a playing position");
    let fixed = search(&mut position, &PieceCount, SearchConfig::new(deepest.depth)).unwrap();
    assert_eq!(
        (deepest.result.score, &deepest.result.best_action),
        (fixed.score, &fixed.best_action)
    );
}

/// A time too long to add to the clock is no limit, not a panic.
#[test]
fn a_time_budget_beyond_the_clock_is_no_limit() {
    let (rules, board) = standard();
    let state = positions::recapture(&board);
    let config = SearchConfig::new(turns(3));
    let run = |budget| deepen(&state, &rules, &board, &PieceCount, config, budget);
    let found = run(time(Duration::MAX));
    assert_eq!(found, run(Budget::default()));
    assert_eq!(found.stopped, Stop::Depth);
}

#[test]
fn a_search_stops_once_looking_deeper_cannot_change_the_outcome() {
    let (rules, board) = standard();
    let cases = [
        (
            "goal step",
            positions::step_onto_goal(&board, Square),
            1,
            Score::win_in(1),
        ),
        (
            "three-action turn",
            positions::three_action_turn(&board),
            1,
            Score::win_in(3),
        ),
        (
            "lost race",
            positions::unstoppable_loss(&board, Square),
            2,
            Score::loss_in(2),
        ),
    ];
    for (name, state, walks, score) in cases {
        // A settled result is reported as such even with nothing left to spend.
        let needed = if walks == 1 {
            nodes(0)
        } else {
            Budget::default()
        };
        for budget in [Budget::default(), needed] {
            let config = SearchConfig::new(turns(64));
            let found = deepen(&state, &rules, &board, &PieceCount, config, budget);
            assert_eq!(found.stopped, Stop::Decided, "{name}");
            assert_eq!(found.iterations.len(), walks, "{name}");
            assert_eq!(found.deepest().result.score, score, "{name}");
        }
    }

    // Circle is to move and has nothing to move.
    let stuck = build(&board, &[(0, 0, Ruby, Square)], Circle);
    let found = deepen(
        &stuck,
        &rules,
        &board,
        &PieceCount,
        SearchConfig::new(turns(64)),
        Budget::default(),
    );
    assert_eq!(found.stopped, Stop::Decided);
    assert_eq!(found.iterations.len(), 1);
    assert_eq!(found.deepest().result.best_action, None);
}

#[test]
fn an_iterative_search_is_a_function_of_its_inputs() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0032);
    let mut cut_short = 0;
    for index in 0..40 {
        let state = random_position(&mut rng, &board, &coords, 3..=8, 3);
        let evaluator = evaluator_for(index);
        let config = SearchConfig::new(turns(3));
        let budget = nodes(150);
        let run =
            |state: &GameState| deepen(state, &rules, &board, evaluator.as_ref(), config, budget);
        let first = run(&state);
        assert_eq!(run(&state), first, "{}", describe(&state));
        let other = shuffled(&board, &entries(&state), state.current_side(), &mut rng);
        assert_eq!(run(&other), first, "{}", describe(&state));
        cut_short += u32::from(first.stopped == Stop::Nodes);
    }
    assert!(cut_short > 5, "the budget bit {cut_short} times");
}

#[test]
fn a_finished_game_cannot_be_searched_iteratively() {
    let (rules, board) = standard();
    let start = positions::step_onto_goal(&board, Square);
    let mut position = SearchPosition::new(&start, &rules, &board).expect("a playing position");
    let _won = position
        .apply(&Action::Move {
            from: Coord::new(0, 5),
            to: Coord::new(0, 6),
        })
        .expect("the winning step is legal");
    let refused = search_iterative(
        &mut position,
        &PieceCount,
        SearchConfig::new(turns(2)),
        Budget::default(),
    );
    assert_eq!(refused, Err(SearchError::NotPlaying(Phase::GameOver)));
    assert_eq!(position.depth(), 1);
}
