//! Properties of the search: what its answer must not depend on, what it must
//! leave exactly as it found it, and what it must never do.
//!
//! What the answer must *be* is `search_vs_reference.rs`'s business: it compares
//! the search with the independent reference, position by position. A property is
//! different evidence. It is something every correct search has on every
//! position, so it can be checked over a corpus without knowing the right answer
//! -- which also means it can catch a mistake the reference shares with the
//! search, such as a misreading of the rules, or one neither of them would make
//! on the positions the comparison happens to visit.
//!
//! The properties, in order:
//!
//! * the result is a function of the position, not of how its map was built, nor
//!   of what was searched before, nor of how deep into a line the root is;
//! * the order moves are tried in changes the work and never the answer;
//! * the evaluator is only ever asked about a position at a turn boundary, from
//!   the root side's point of view, and exactly once per leaf;
//! * the statistics add up, and the chosen action is one the engine accepts;
//! * a faster win beats a slower one wherever each is listed, and a result that
//!   is already proven is still proven when the search looks further;
//! * a position and its image on the other side of the board are worth the same;
//! * a turn is short: at most one action per stage, which is what lets the search
//!   count depth without ever being told how long a turn is.
//!
//! A few hand-traced results close it, for what no corpus can say: exact numbers
//! on a position small enough to follow by eye. Corpora are described in
//! `common/corpus.rs`; each test asserts that its own reached what it is for.

mod common;

use std::cell::Cell;

use amalgam_ai::{
    search, Depth, Evaluation, Evaluator, MoveOrder, Pruning, Score, ScoreKind, SearchConfig,
    SearchError, SearchResult, SearchStats, TableSize,
};
use amalgam_engine::PieceKind::Ruby;
use amalgam_engine::Side::{Circle, Square};
use amalgam_engine::{
    turn, Action, Board, Coord, GameState, Phase, Rules, SearchPosition, Side, TurnStage,
};

use common::corpus::{all_coords, mid_turn_states, playout, random_position, scenario_states};
use common::reference::minimax;
use common::rng::Rng;
use common::{build, describe, entries, evaluator_for, half_turn, positions, shuffled, PieceCount};

fn standard() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

fn config(depth: u32, pruning: Pruning) -> SearchConfig {
    SearchConfig {
        pruning,
        ..SearchConfig::new(Depth::new(depth).expect("a depth of at least one turn"))
    }
}

/// [`config`] with no transposition table, for a test that says exactly which
/// positions are visited.
fn without_table(depth: u32, pruning: Pruning) -> SearchConfig {
    SearchConfig {
        table: TableSize::Off,
        ..config(depth, pruning)
    }
}

/// Search `state` from a fresh root.
fn run(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    config: SearchConfig,
) -> SearchResult {
    let mut position = SearchPosition::new(state, rules, board).expect("a playing position");
    search(&mut position, evaluator, config).expect("a playing position can be searched")
}

fn step(from: (i32, i32), to: (i32, i32)) -> Action {
    Action::Move {
        from: Coord::new(from.0, from.1),
        to: Coord::new(to.0, to.1),
    }
}

/// A heuristic value: what `PieceCount` says, as a `Score`.
fn points(value: i32) -> Score {
    Score::from(Evaluation::clamped(i64::from(value)))
}

/// The positions worked out by hand, each with a depth that is cheap for it:
/// every stage of the longest turn among them.
fn hand_positions(rules: &Rules, board: &Board) -> Vec<(&'static str, GameState, u32)> {
    let chain = positions::three_action_turn(board);
    let mut list = vec![
        ("goal step", positions::step_onto_goal(board, Square), 2),
        (
            "goal step, Circle",
            positions::step_onto_goal(board, Circle),
            2,
        ),
        ("lost race", positions::unstoppable_loss(board, Square), 3),
        ("two-action turn", positions::two_action_turn(board), 2),
        ("recapture", positions::recapture(board), 2),
        (
            "stuck Ruby, Square",
            positions::stuck_ruby(board, Square),
            2,
        ),
        (
            "stuck Ruby, Circle",
            positions::stuck_ruby(board, Circle),
            2,
        ),
        (
            "slower win first",
            positions::slower_win_listed_first(board),
            2,
        ),
        ("three-action turn", chain.clone(), 2),
    ];
    for mid in mid_turn_states(&chain, rules, board, 3) {
        list.push(("three-action turn, partway", mid, 2));
    }
    list
}

// ---------------------------------------------------------------------------
// What the result does not depend on.
// ---------------------------------------------------------------------------

/// `GameState` keeps its pieces in a hash map, whose iteration order is
/// randomized per map and follows nothing about the position. Everything the
/// search reads from it -- the legal actions, their order, the tie-break that
/// picks the root action -- must therefore come out the same however the map was
/// filled, or the same position would be played differently from one run to the
/// next. Each position here is rebuilt from its own pieces in three random
/// orders, and the whole result, statistics included, must be identical.
#[test]
fn the_answer_does_not_depend_on_the_order_the_pieces_were_inserted_in() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0010);

    let mut rebuilds = 0u64;
    let mut orders_that_differed = 0u64;
    let mut positions_with_tied_actions = 0u64;

    // Depth one on busy positions, two on sparse ones.
    for (count, pieces, radius, depth) in [(120, 2..=8, 3, 1), (40, 2..=5, 2, 2)] {
        for index in 0..count {
            let state = random_position(&mut rng, &board, &coords, pieces.clone(), radius);
            let evaluator = evaluator_for(index);
            let settings = config(depth, Pruning::AlphaBeta);
            let baseline = run(&state, &rules, &board, evaluator.as_ref(), settings);

            // The tie-break is only exercised where several root actions are
            // equally good.
            let oracle = minimax(&state, &rules, &board, evaluator.as_ref(), depth);
            let best = oracle
                .root_values
                .iter()
                .filter(|(_, value)| *value == oracle.score)
                .count();
            positions_with_tied_actions += (best > 1) as u64;

            let listed = entries(&state);
            for _ in 0..3 {
                let other = shuffled(&board, &listed, state.current_side(), &mut rng);
                orders_that_differed += (entries(&other) != listed) as u64;
                let again = run(&other, &rules, &board, evaluator.as_ref(), settings);
                assert_eq!(again, baseline, "{}", describe(&state));
                rebuilds += 1;
            }
        }
    }
    assert_eq!(rebuilds, 480);
    assert!(
        orders_that_differed > rebuilds / 2,
        "the rebuilt maps mostly iterated in the same order ({orders_that_differed} of \
         {rebuilds}): the test is not testing order"
    );
    assert!(
        positions_with_tied_actions > 20,
        "too few positions had equally good root actions: {positions_with_tied_actions}"
    );
}

/// A search must not carry anything from one run to the next -- not its action
/// buffers, not a statistic, not a window. The same position is searched with
/// four different settings in turn, then again in the opposite order, then from
/// scratch: every setting must give one answer.
#[test]
fn a_search_leaves_nothing_behind_for_the_next_one() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0012);

    let mut states: Vec<GameState> = hand_positions(&rules, &board)
        .into_iter()
        .map(|(_, state, _)| state)
        .collect();
    for _ in 0..30 {
        states.push(random_position(&mut rng, &board, &coords, 2..=6, 2));
    }

    let settings = [
        config(2, Pruning::Off),
        config(3, Pruning::AlphaBeta),
        config(1, Pruning::Off),
        config(2, Pruning::AlphaBeta),
    ];
    for (index, state) in states.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let mut position = SearchPosition::new(state, &rules, &board).expect("a playing position");
        let first: Vec<SearchResult> = settings
            .iter()
            .map(|&each| search(&mut position, evaluator.as_ref(), each).unwrap())
            .collect();
        for (which, &each) in settings.iter().enumerate().rev() {
            let again = search(&mut position, evaluator.as_ref(), each).unwrap();
            assert_eq!(again, first[which], "{each:?}; {}", describe(state));
        }
        for (which, &each) in settings.iter().enumerate() {
            let fresh = run(state, &rules, &board, evaluator.as_ref(), each);
            assert_eq!(fresh, first[which], "{each:?}; {}", describe(state));
        }
    }
}

/// A root need not be a fresh position: the caller may already have applied some
/// actions to it and be holding their undo tokens. The search measures from where
/// it finds the position -- a win two actions on from here is a win in two, however
/// many actions the caller has taken -- and the caller's tokens are as good
/// afterwards as before.
///
/// From the position of the longest turn: after the first step the win is two
/// actions away (the launch, the fire), after the launch it is one.
#[test]
fn a_search_from_partway_through_a_line_measures_from_where_it_starts() {
    let (rules, board) = standard();
    let start = positions::three_action_turn(&board);
    let mut position = SearchPosition::new(&start, &rules, &board).expect("a playing position");
    let root_key = position.key();

    let outer = position
        .apply(&step((3, 0), (2, 0)))
        .expect("the first step of the turn is legal");
    assert_eq!(position.depth(), 1);
    let key_after_step = position.key();

    for pruning in [Pruning::Off, Pruning::AlphaBeta] {
        let from_here = search(&mut position, &PieceCount, config(1, pruning)).unwrap();
        assert_eq!(from_here.score.kind(), ScoreKind::Win { in_actions: 2 });
        assert_eq!(position.depth(), 1);
        assert_eq!(position.key(), key_after_step);

        // The same position as a fresh root gives the same answer.
        let fresh = run(
            &position.to_game_state(),
            &rules,
            &board,
            &PieceCount,
            config(1, pruning),
        );
        assert_eq!(from_here, fresh);
    }

    let mut options = Vec::new();
    position.legal_actions_into(&mut options);
    let launch = options
        .iter()
        .find(|action| matches!(action, Action::Launch { target, .. } if *target == Coord::new(-3, 0)))
        .cloned()
        .expect("the launch to (-3,0) is offered");
    let inner = position.apply(&launch).expect("the launch is legal");
    assert_eq!(position.depth(), 2);

    let from_there = search(&mut position, &PieceCount, config(1, Pruning::AlphaBeta)).unwrap();
    assert_eq!(from_there.score.kind(), ScoreKind::Win { in_actions: 1 });
    assert_eq!(position.depth(), 2);

    // The caller's tokens still work, innermost first.
    position.undo(inner);
    assert_eq!(position.depth(), 1);
    assert_eq!(position.key(), key_after_step);
    position.undo(outer);
    assert_eq!(position.depth(), 0);
    assert_eq!(position.key(), root_key);
}

/// Move ordering changes what alpha-beta leaves out and nothing else: the ordered
/// search and the engine-order one give one score and one action.
/// `search_vs_reference.rs` holds both to the reference where it can follow; this
/// holds them to each other where it cannot: on full boards two turns deep
/// (ability-biased playouts from the standard scenario, and the same positions
/// after a first action that leaves the turn open) and in crowded corners three
/// turns deep.
#[test]
fn move_ordering_changes_the_work_and_never_the_answer() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0018);

    let (_, opening) = scenario_states(&rules, &board)
        .into_iter()
        .find(|(name, _)| *name == "standard")
        .expect("there is a standard scenario");
    let mut cases: Vec<(GameState, u32)> = Vec::new();
    for state in playout(&opening, &rules, &board, &mut rng, 24)
        .into_iter()
        .step_by(2)
    {
        let mid = mid_turn_states(&state, &rules, &board, 1)
            .into_iter()
            .next();
        cases.extend([Some(state), mid].into_iter().flatten().map(|s| (s, 2)));
    }
    let full_boards = cases.len();
    for _ in 0..16 {
        cases.push((random_position(&mut rng, &board, &coords, 5..=7, 2), 3));
    }

    let (mut in_order_nodes, mut ordered_nodes, mut reordered, mut mid_turn) = (0, 0, 0, 0);
    for (index, (state, depth)) in cases.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let ordered_config = config(*depth, Pruning::AlphaBeta);
        let in_order_config = SearchConfig {
            order: MoveOrder::Canonical,
            ..ordered_config
        };
        let in_order = run(state, &rules, &board, evaluator.as_ref(), in_order_config);
        let ordered = run(state, &rules, &board, evaluator.as_ref(), ordered_config);
        assert_eq!(
            (ordered.score, &ordered.best_action),
            (in_order.score, &in_order.best_action),
            "depth {depth}; {}",
            describe(state)
        );
        in_order_nodes += in_order.stats.nodes;
        ordered_nodes += ordered.stats.nodes;
        reordered += usize::from(ordered.stats.nodes != in_order.stats.nodes);
        mid_turn += usize::from(state.turn().stage != TurnStage::Start);
    }
    eprintln!(
        "{full_boards} full boards of {} cases, {mid_turn} mid-turn, {reordered} reordered; \
         {ordered_nodes} nodes ordered against {in_order_nodes}",
        cases.len()
    );
    assert!(full_boards >= 12, "{full_boards}");
    assert!(
        mid_turn >= 3,
        "too few roots in the middle of a turn: {mid_turn}"
    );
    // In a flat position the first reply already refutes every move, and
    // there is nothing for ordering to improve; it must still matter on many.
    assert!(reordered >= 8, "{reordered}");
    assert!(ordered_nodes < in_order_nodes);
}

// ---------------------------------------------------------------------------
// What the evaluator is asked.
// ---------------------------------------------------------------------------

/// An evaluator that remembers what it was asked and answers as another does.
struct Witness<'a> {
    inner: &'a dyn Evaluator,
    root_side: Side,
    calls: Cell<u64>,
    mid_turn: Cell<u64>,
    from_another_side: Cell<u64>,
}

impl Evaluator for Witness<'_> {
    fn evaluate(&self, position: &SearchPosition<'_>, perspective: Side) -> Evaluation {
        self.calls.set(self.calls.get() + 1);
        if position.turn_stage() != TurnStage::Start {
            self.mid_turn.set(self.mid_turn.get() + 1);
        }
        if perspective != self.root_side {
            self.from_another_side.set(self.from_another_side.get() + 1);
        }
        assert_eq!(
            position.phase(),
            Phase::Playing,
            "a finished game has a result, not an evaluation"
        );
        self.inner.evaluate(position, perspective)
    }
}

/// Roots of every kind a search is asked about, each paired with a depth that is
/// cheap for it: busy positions at one turn, sparse ones at two, roots in the
/// middle of a turn, and the hand-built positions.
fn roots(rules: &Rules, board: &Board, rng: &mut Rng) -> Vec<(GameState, u32)> {
    let coords = all_coords();
    let mut list = Vec::new();
    for _ in 0..80 {
        list.push((random_position(rng, board, &coords, 2..=8, 3), 1));
    }
    for _ in 0..30 {
        list.push((random_position(rng, board, &coords, 2..=5, 2), 2));
    }
    for _ in 0..120 {
        let start = random_position(rng, board, &coords, 3..=9, 3);
        let mids = mid_turn_states(&start, rules, board, 3);
        let stride = (mids.len() / 3).max(1);
        list.extend(mids.into_iter().step_by(stride).take(3).map(|mid| (mid, 1)));
    }
    for (_, state, depth) in hand_positions(rules, board) {
        list.push((state, depth));
    }
    list
}

/// The horizon is a turn boundary, never the middle of a turn: a position with a
/// piece already moved and an ability still pending is not one whose value means
/// anything, and a search that stopped there would be comparing half-turns. So the
/// evaluator is asked about positions at `TurnStage::Start` only, always from the
/// root side's point of view (the search keeps one fixed perspective), only ever
/// about a game still being played, and once for every leaf -- no more, because a
/// leaf is not evaluated twice, and no fewer, because a leaf nobody evaluated
/// would be a number invented by the search.
///
/// Roots in the middle of a turn are included: they finish that turn before the
/// depth counts, so even they reach the horizon at a boundary.
#[test]
fn the_evaluator_is_only_asked_about_turn_boundaries_from_the_roots_side_once_per_leaf() {
    let (rules, board) = standard();
    let mut rng = Rng::new(0x005E_A2C4_0013);

    let mut searches = 0u64;
    let mut evaluations = 0u64;
    let mut with_no_action_nodes = 0u64;
    let mut mid_turn_roots = 0u64;
    let mut circle_roots = 0u64;

    for (index, (state, depth)) in roots(&rules, &board, &mut rng).iter().enumerate() {
        let inner = evaluator_for(index);
        for pruning in [Pruning::Off, Pruning::AlphaBeta] {
            let settings = config(*depth, pruning);
            let witness = Witness {
                inner: inner.as_ref(),
                root_side: state.current_side(),
                calls: Cell::new(0),
                mid_turn: Cell::new(0),
                from_another_side: Cell::new(0),
            };
            let result = run(state, &rules, &board, &witness, settings);
            let context = || format!("{settings:?}; {}", describe(state));

            assert_eq!(
                witness.mid_turn.get(),
                0,
                "asked about a position in the middle of a turn; {}",
                context()
            );
            assert_eq!(
                witness.from_another_side.get(),
                0,
                "asked from the other side's point of view; {}",
                context()
            );
            assert_eq!(
                witness.calls.get(),
                result.stats.horizon_leaves + result.stats.no_action_nodes,
                "evaluations are the horizon leaves and the positions with nothing to do; {}",
                context()
            );

            searches += 1;
            evaluations += witness.calls.get();
            with_no_action_nodes += (result.stats.no_action_nodes > 0) as u64;
            mid_turn_roots += (state.turn().stage != TurnStage::Start) as u64;
            circle_roots += (state.current_side() == Circle) as u64;
        }
    }
    eprintln!(
        "{searches} searches, {evaluations} evaluations, {with_no_action_nodes} with no-action \
         nodes, {mid_turn_roots} from mid-turn roots, {circle_roots} from Circle roots"
    );
    assert!(searches > 300, "{searches}");
    assert!(evaluations > searches, "{evaluations}");
    assert!(
        with_no_action_nodes > 0,
        "no search met a position with nothing to do"
    );
    assert!(mid_turn_roots > 50, "{mid_turn_roots}");
    assert!(circle_roots > 50, "{circle_roots}");
}

// ---------------------------------------------------------------------------
// The shape of the answer.
// ---------------------------------------------------------------------------

/// A game that is over has nothing to search: its result is the engine's, and the
/// search only ever reads a result, never produces one. `SearchPosition` refuses
/// a finished game as a *root*, but one can become finished after the root is
/// built -- by an action the caller applies -- and the search must say so rather
/// than invent something, and leave the position alone for the caller to undo.
#[test]
fn a_finished_game_cannot_be_searched_and_the_refusal_changes_nothing() {
    let (rules, board) = standard();
    let start = positions::step_onto_goal(&board, Square);
    let mut position = SearchPosition::new(&start, &rules, &board).expect("a playing position");
    let before = position.key();

    let token = position
        .apply(&step((0, 5), (0, 6)))
        .expect("the winning step is legal");
    assert_eq!(position.phase(), Phase::GameOver);
    let key_when_over = position.key();

    for pruning in [Pruning::AlphaBeta, Pruning::Off] {
        let refused = search(&mut position, &PieceCount, config(2, pruning));
        assert_eq!(refused, Err(SearchError::NotPlaying(Phase::GameOver)));
        assert_eq!(position.depth(), 1);
        assert_eq!(position.key(), key_when_over);
    }
    let message = SearchError::NotPlaying(Phase::GameOver).to_string();
    assert!(message.contains("GameOver"), "{message}");

    // Taking the move back leaves a position that can be searched again.
    position.undo(token);
    assert_eq!(position.key(), before);
    let again = search(&mut position, &PieceCount, config(1, Pruning::AlphaBeta)).unwrap();
    assert_eq!(again.score, Score::win_in(1));
}

/// Over every kind of root: the statistics are consistent with each other and
/// with the unpruned search, and the action chosen is one the engine accepts --
/// the bot-side half of "every bot-selected action must be accepted by the
/// authoritative engine" (plan Section 29), checked on the real transition path,
/// not the search's own.
#[test]
fn the_statistics_add_up_and_the_chosen_action_is_one_the_engine_accepts() {
    let (rules, board) = standard();
    let mut rng = Rng::new(0x005E_A2C4_0016);

    let mut roots_without_actions = 0u64;
    let mut searches_that_pruned = 0u64;
    let mut accepted = 0u64;

    for (index, (state, depth)) in roots(&rules, &board, &mut rng).iter().enumerate() {
        let evaluator = evaluator_for(index);
        let side = state.current_side();
        let legal = turn::legal_actions(state, &rules, &board, side);

        let plain = run(
            state,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::Off),
        );
        let pruned = run(
            state,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::AlphaBeta),
        );
        let context = || describe(state);

        for result in [&plain, &pruned] {
            let stats = &result.stats;
            assert_eq!(stats.nodes, 1 + stats.atomic_actions, "{}", context());
            assert!(
                stats.completed_turns + stats.terminal_nodes <= stats.atomic_actions,
                "an applied action is at most one of: a turn boundary, a result; {}",
                context()
            );
            assert!(
                stats.terminal_nodes + stats.horizon_leaves + stats.no_action_nodes <= stats.nodes,
                "{}",
                context()
            );

            match &result.best_action {
                None => assert!(
                    legal.is_empty(),
                    "no action chosen, but some are legal; {}",
                    context()
                ),
                Some(action) => {
                    assert!(legal.contains(action), "{}", context());
                    let mut next = state.clone();
                    turn::apply_action(&mut next, &rules, &board, side, action.clone())
                        .unwrap_or_else(|err| panic!("{err:?}: {}", context()));
                    accepted += 1;
                }
            }
            assert_eq!(
                result.best_action.is_none(),
                legal.is_empty(),
                "{}",
                context()
            );
        }

        assert_eq!(plain.stats.cutoffs, 0, "{}", context());
        assert_eq!(plain.stats.table_probes, 0, "{}", context());
        assert_eq!(pruned.score, plain.score, "{}", context());
        assert_eq!(pruned.best_action, plain.best_action, "{}", context());
        assert!(pruned.stats.nodes <= plain.stats.nodes, "{}", context());
        // A pruned search walks the unpruned tree with subtrees left out, so it
        // is smaller exactly when it cut something or the table answered.
        assert_eq!(
            pruned.stats.cutoffs > 0 || pruned.stats.table_hits > 0,
            pruned.stats.nodes < plain.stats.nodes,
            "{}",
            context()
        );
        // A position is looked up once, and then answered or searched.
        assert!(
            pruned.stats.table_hits + pruned.stats.table_stores <= pruned.stats.table_probes,
            "{}",
            context()
        );
        searches_that_pruned += (pruned.stats.cutoffs > 0) as u64;
        roots_without_actions += legal.is_empty() as u64;
    }
    eprintln!(
        "{accepted} chosen actions accepted, {searches_that_pruned} roots where alpha-beta \
         pruned, {roots_without_actions} roots with nothing to play"
    );
    assert!(accepted > 200, "{accepted}");
    assert!(searches_that_pruned > 15, "{searches_that_pruned}");
    assert!(roots_without_actions > 0, "no root had nothing to play");
}

/// A win that comes sooner is worth more than one that comes later, wherever each
/// stands in the list of actions -- or a search that kept the first win it met
/// would shuffle forever when a quicker one is on offer. Here Circle can win in
/// three actions (a Move, a Launch, a Fire) or in one (a Void steps onto the
/// goal), and the engine lists the three-action line first.
#[test]
fn the_faster_win_is_taken_even_when_a_slower_one_is_listed_first() {
    let (rules, board) = standard();
    let state = positions::slower_win_listed_first(&board);
    let slow = step((-3, 0), (-2, 0));
    let fast = step((0, -5), (0, -6));

    let legal = turn::legal_actions(&state, &rules, &board, Circle);
    let listed_at = |wanted: &Action| {
        legal
            .iter()
            .position(|a| a == wanted)
            .expect("a legal action")
    };
    assert!(
        listed_at(&slow) < listed_at(&fast),
        "the slow win has to come first for this test to say anything"
    );

    // Both are wins, and the reference puts them at three actions and at one.
    let oracle = minimax(&state, &rules, &board, &PieceCount, 1);
    let value_of = |wanted: &Action| {
        oracle
            .root_values
            .iter()
            .find(|(action, _)| action == wanted)
            .map(|(_, value)| *value)
            .expect("a root action")
    };
    assert_eq!(value_of(&slow), Score::win_in(3));
    assert_eq!(value_of(&fast), Score::win_in(1));

    for depth in 1..=3 {
        for pruning in [Pruning::Off, Pruning::AlphaBeta] {
            let result = run(&state, &rules, &board, &PieceCount, config(depth, pruning));
            let context = format!("depth {depth}, {pruning:?}");
            assert_eq!(result.score, Score::win_in(1), "{context}");
            assert_eq!(result.best_action, Some(fast.clone()), "{context}");
        }
    }
}

/// Looking further never undoes a proven result. If a search to some depth finds
/// that the root side wins, a search one turn deeper still finds a win -- the
/// same line is still there and the new nodes lie below its horizon, so the most
/// the extra depth can add is a faster one; if it finds that the root side loses,
/// every line still loses and the extra depth can only find the loss sooner.
/// Terminal results read from the engine are exact however deep the search
/// goes, so a failure here means a result was being judged by the horizon.
#[test]
fn a_proven_result_is_never_lost_by_looking_further() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0015);

    let mut states: Vec<GameState> = hand_positions(&rules, &board)
        .into_iter()
        .map(|(_, state, _)| state)
        .collect();
    for _ in 0..100 {
        states.push(random_position(&mut rng, &board, &coords, 2..=5, 2));
    }

    let mut proven_wins = 0u64;
    let mut proven_losses = 0u64;
    for (index, state) in states.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let scores: Vec<Score> = (1..=3)
            .map(|depth| {
                run(
                    state,
                    &rules,
                    &board,
                    evaluator.as_ref(),
                    config(depth, Pruning::AlphaBeta),
                )
                .score
            })
            .collect();
        for (depth, pair) in scores.windows(2).enumerate() {
            let (shallow, deeper) = (pair[0], pair[1]);
            let context = || {
                format!(
                    "depth {} then {}: {shallow} then {deeper}; {}",
                    depth + 1,
                    depth + 2,
                    describe(state)
                )
            };
            match shallow.kind() {
                ScoreKind::Win { .. } => {
                    assert!(deeper >= shallow, "a proven win was lost; {}", context());
                    proven_wins += 1;
                }
                ScoreKind::Loss { .. } => {
                    assert!(
                        deeper <= shallow,
                        "a proven loss was escaped; {}",
                        context()
                    );
                    proven_losses += 1;
                }
                ScoreKind::Heuristic(_) => {}
            }
        }
    }
    assert!(proven_wins > 50, "{proven_wins}");
    assert!(proven_losses > 5, "{proven_losses}");
}

/// The sides are the same game: the rules give each the same pieces and mirror
/// goals, and the standard board is symmetric about its centre. So a position, and
/// the position got by negating every coordinate and exchanging the sides (the
/// side to move too), are one game with the roles swapped, and a search that kept
/// its perspective straight must value them identically. A search that, say,
/// maximized for Square whoever was to move, or took the wrong side's goal for a
/// terminal result, would not.
///
/// Without pruning the two trees are the same tree walked in a different order
/// (the engine's order is by coordinate, which the half turn reverses), so every
/// count must agree too; with pruning only the value can.
#[test]
fn a_position_and_its_half_turn_image_are_worth_the_same() {
    let (rules, board) = standard();
    let coords = all_coords();
    for coord in &coords {
        assert!(
            board.is_on_board(Coord::new(-coord.x, -coord.y)),
            "the board is not symmetric about its centre at {coord:?}"
        );
    }
    let mut rng = Rng::new(0x005E_A2C4_0017);

    let mut cases: Vec<(GameState, u32)> = hand_positions(&rules, &board)
        .into_iter()
        .filter(|(_, state, _)| state.turn().stage == TurnStage::Start)
        .map(|(_, state, depth)| (state, depth))
        .collect();
    for (count, pieces, radius, depth) in [(120, 2..=8, 3, 1), (40, 2..=5, 2, 2)] {
        for _ in 0..count {
            cases.push((
                random_position(&mut rng, &board, &coords, pieces.clone(), radius),
                depth,
            ));
        }
    }

    let (mut wins, mut losses, mut heuristic, mut circle_roots) = (0u64, 0u64, 0u64, 0u64);
    for (index, (state, depth)) in cases.iter().enumerate() {
        let evaluator = evaluator_for(index);
        let image = half_turn(state, &board);
        let context = || format!("depth {depth}; {}", describe(state));

        let plain = run(
            state,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::Off),
        );
        let image_plain = run(
            &image,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::Off),
        );
        assert_eq!(image_plain.score, plain.score, "{}", context());
        assert_eq!(image_plain.stats, plain.stats, "{}", context());

        let pruned = run(
            state,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::AlphaBeta),
        );
        let image_pruned = run(
            &image,
            &rules,
            &board,
            evaluator.as_ref(),
            config(*depth, Pruning::AlphaBeta),
        );
        assert_eq!(pruned.score, plain.score, "{}", context());
        assert_eq!(image_pruned.score, plain.score, "{}", context());

        match plain.score.kind() {
            ScoreKind::Win { .. } => wins += 1,
            ScoreKind::Loss { .. } => losses += 1,
            ScoreKind::Heuristic(_) => heuristic += 1,
        }
        circle_roots += (state.current_side() == Circle) as u64;
    }
    assert!(
        wins > 10 && losses > 5 && heuristic > 50,
        "{wins} {losses} {heuristic}"
    );
    assert!(circle_roots > 30, "{circle_roots}");
}

// ---------------------------------------------------------------------------
// How long a turn is.
// ---------------------------------------------------------------------------

/// How far into a turn a stage is. The stages only ever advance.
fn stage_rank(stage: TurnStage) -> usize {
    match stage {
        TurnStage::Start => 0,
        TurnStage::PostPrimary => 1,
        TurnStage::PostLaunch => 2,
    }
}

/// How many stages a turn has: and so, since every action that leaves the turn
/// going advances it, the most actions one side can take in a row.
const STAGES: usize = 3;

/// Every turn the walk found, by the number of actions it took.
#[derive(Debug, Default)]
struct Turns {
    /// Turns that ended with the move passing to the other side.
    ended_after: [u64; STAGES + 1],
    /// Turns that ended with a win.
    won_after: [u64; STAGES + 1],
}

/// Walk every way `side` can finish the turn it is in, `taken` actions into it.
fn walk_turn(position: &mut SearchPosition<'_>, side: Side, taken: usize, turns: &mut Turns) {
    let mut actions = Vec::new();
    position.legal_actions_into(&mut actions);
    for action in &actions {
        let stage_before = stage_rank(position.turn_stage());
        let token = position.apply(action).expect("a listed action applies");
        let taken = taken + 1;
        assert!(
            taken <= STAGES,
            "a turn took {taken} actions, the last {action:?}"
        );
        if position.phase() == Phase::GameOver {
            turns.won_after[taken] += 1;
        } else if position.side_to_move() != side {
            turns.ended_after[taken] += 1;
        } else {
            assert!(
                stage_rank(position.turn_stage()) > stage_before,
                "{action:?} went on with the turn but did not advance its stage"
            );
            walk_turn(position, side, taken, turns);
        }
        position.undo(token);
    }
}

/// The search counts depth without ever being told how long a turn can be: it
/// lets the same side keep choosing until the side to move changes. That is sound
/// because the engine guarantees a turn is short -- every action that does not end
/// the turn advances it from `Start` to `PostPrimary` to `PostLaunch`, and never
/// back -- so a side can take at most one action per stage, three in all, and the
/// recursion is bounded by `3 x depth`.
///
/// This walks every way to finish a turn from a corpus of positions and checks
/// the bound holds on every line, that each action which goes on really advances
/// the stage, and that all three lengths occur (the three-action turn is the
/// Move, Launch, Fire of `positions::three_action_turn`).
#[test]
fn a_turn_never_takes_more_atomic_actions_than_the_stages_allow() {
    let (rules, board) = standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0014);

    let mut starts = vec![
        positions::three_action_turn(&board),
        positions::two_action_turn(&board),
        positions::slower_win_listed_first(&board),
    ];
    for _ in 0..60 {
        starts.push(random_position(&mut rng, &board, &coords, 3..=9, 3));
    }

    let mut turns = Turns::default();
    for state in &starts {
        let mut position = SearchPosition::new(state, &rules, &board).expect("a playing position");
        let key = position.key();
        walk_turn(&mut position, state.current_side(), 0, &mut turns);
        assert_eq!(position.depth(), 0);
        assert_eq!(position.key(), key);
    }
    eprintln!("{turns:#?}");
    // `ended_after` has `STAGES + 1` slots, so this covers lengths 1 to `STAGES`.
    for (length, &ended) in turns.ended_after.iter().enumerate().skip(1) {
        assert!(ended > 0, "no turn of {length} actions ended in a pass");
    }
    assert_eq!(turns.ended_after[0], 0);
    assert!(turns.won_after[1] > 0 && turns.won_after[2] > 0 && turns.won_after[3] > 0);
}

// ---------------------------------------------------------------------------
// Worked by hand.
// ---------------------------------------------------------------------------

/// A result is scored by how many *atomic actions* from the root it comes, not
/// how many turns: the step onto the goal is one action, the Move-Launch-Fire
/// turn is three (and still a single turn deep), and a loss that needs the
/// opponent's reply is two.
#[test]
fn a_result_is_scored_by_how_many_atomic_actions_away_it_is() {
    let (rules, board) = standard();

    let goal = run(
        &positions::step_onto_goal(&board, Square),
        &rules,
        &board,
        &PieceCount,
        config(1, Pruning::AlphaBeta),
    );
    assert_eq!(goal.score.kind(), ScoreKind::Win { in_actions: 1 });
    assert_eq!(goal.best_action, Some(step((0, 5), (0, 6))));

    let chain = run(
        &positions::three_action_turn(&board),
        &rules,
        &board,
        &PieceCount,
        config(1, Pruning::AlphaBeta),
    );
    assert_eq!(chain.score.kind(), ScoreKind::Win { in_actions: 3 });
    assert_eq!(chain.best_action, Some(step((3, 0), (2, 0))));

    // The Void needs one action of its own, and Square has none that stops it:
    // out of sight at one turn (a Ruby against a Void, 0), a loss at two.
    let lost = positions::unstoppable_loss(&board, Square);
    let first = turn::legal_actions(&lost, &rules, &board, Square)[0].clone();
    let shallow = run(
        &lost,
        &rules,
        &board,
        &PieceCount,
        config(1, Pruning::AlphaBeta),
    );
    assert_eq!(shallow.score, points(0));
    assert_eq!(shallow.best_action, Some(first.clone()));
    for depth in [2, 3] {
        let deep = run(
            &lost,
            &rules,
            &board,
            &PieceCount,
            config(depth, Pruning::AlphaBeta),
        );
        assert_eq!(
            deep.score.kind(),
            ScoreKind::Loss { in_actions: 2 },
            "depth {depth}"
        );
        // Every action loses alike, so the first in the engine's order is kept.
        assert_eq!(deep.best_action, Some(first.clone()), "depth {depth}");
    }
}

/// A side with nothing to play has no result -- nobody has won, nothing was
/// done -- so it is valued where it stands, by the evaluator, never counted as a
/// loss or a win. At the root the search answers with no action; inside the tree
/// the position is a leaf.
///
/// The positions and the numbers are those of `reference_oracle.rs`, worked out
/// there by hand.
#[test]
fn a_side_with_nothing_to_play_is_valued_where_it_stands() {
    let (rules, board) = standard();

    // At the root: Circle to move with no pieces, one Square piece on the board.
    let state = build(&board, &[(0, 0, Ruby, Square)], Circle);
    for depth in 1..=3 {
        for pruning in [Pruning::Off, Pruning::AlphaBeta] {
            let settings = without_table(depth, pruning);
            let result = run(&state, &rules, &board, &PieceCount, settings);
            assert_eq!(result.best_action, None);
            assert_eq!(result.score, points(-10));
            assert_eq!(
                result.stats,
                SearchStats {
                    nodes: 1,
                    no_action_nodes: 1,
                    ..SearchStats::default()
                }
            );
        }
    }

    // In the tree: whatever Square's free Void does with its eight steps leaves
    // Circle's Ruby, held at the tip of the board, with nothing to do. Those eight
    // are worth four pieces against one, +30 each, and they come first in the
    // engine's order; the blockers' steps let the Ruby out and are worth less.
    let stuck = positions::stuck_ruby(&board, Square);
    for pruning in [Pruning::Off, Pruning::AlphaBeta] {
        let result = run(
            &stuck,
            &rules,
            &board,
            &PieceCount,
            without_table(2, pruning),
        );
        assert_eq!(result.score, points(30));
        assert_eq!(result.best_action, Some(step((-4, 0), (-5, -1))));
        // Every Circle node here has one reply or none, so there is nothing for
        // alpha-beta to skip and both searches walk the same tree.
        assert_eq!(
            result.stats,
            SearchStats {
                nodes: 31,
                atomic_actions: 30,
                completed_turns: 30,
                terminal_nodes: 0,
                horizon_leaves: 11,
                no_action_nodes: 8,
                cutoffs: 0,
                ..SearchStats::default()
            },
            "{pruning:?}"
        );
    }

    // At one turn those same eight are horizon leaves: the horizon is looked at
    // first, so they are leaves and not positions with nothing to do.
    let shallow = run(
        &stuck,
        &rules,
        &board,
        &PieceCount,
        config(1, Pruning::AlphaBeta),
    );
    assert_eq!(shallow.score, points(30));
    assert_eq!(shallow.stats.no_action_nodes, 0);
    assert_eq!(shallow.stats.horizon_leaves, 19);
}

/// Where alpha-beta cuts in the engine's order, traced by hand. Square's Ruby has
/// eight steps; Circle's reply to each is a minimum, and Square keeps the best so
/// far, so once a reply is known to be no better than the best step already found
/// the rest of that reply's siblings cannot matter.
///
/// ```text
///   step      replies seen   why it stopped
///   (-1,-1)       14         first step: nothing to compare with, all 14 are looked at (-10)
///   (-1,0)         1         the first reply is -10, no better than the -10 in hand: cut
///   (-1,1)         1         the same
///   (0,-1)         1         the first reply takes the Ruby: a loss, worse than -10: cut
///   (0,1)          1         the first reply is -10: cut
///   (1,-1)         1         the Ruby took the Pearl; Circle's Ruby takes it back at once: cut
///   (1,0)          1         the same
///   (1,1)          2         the first reply is 0, better for Square than the -10 in hand,
///                            so no cut yet; the second takes the Ruby: cut
/// ```
///
/// That is 22 replies after the 8 steps -- 30 actions and 7 cutoffs -- against
/// the 102 actions of the full tree (the table in `reference_oracle.rs`). The cut
/// after the first reply at (-1,0) is at a *tie* with the best step in hand, so
/// this also pins that a value equal to alpha cuts (`alpha >= beta`) and does not
/// merely fail to improve: with `>` the tree would be larger and the best action
/// the same.
#[test]
fn pruning_cuts_exactly_where_a_trace_by_hand_says_it_does() {
    let (rules, board) = standard();
    let state = positions::recapture(&board);

    let plain = run(
        &state,
        &rules,
        &board,
        &PieceCount,
        without_table(2, Pruning::Off),
    );
    assert_eq!(plain.score, points(-10));
    assert_eq!(plain.best_action, Some(step((0, 0), (-1, -1))));
    assert_eq!(
        plain.stats,
        SearchStats {
            nodes: 103,
            atomic_actions: 102,
            completed_turns: 91,
            terminal_nodes: 11,
            horizon_leaves: 83,
            no_action_nodes: 0,
            cutoffs: 0,
            ..SearchStats::default()
        }
    );

    let pruned = run(
        &state,
        &rules,
        &board,
        &PieceCount,
        SearchConfig {
            order: MoveOrder::Canonical,
            ..without_table(2, Pruning::AlphaBeta)
        },
    );
    assert_eq!(pruned.score, plain.score);
    assert_eq!(pruned.best_action, plain.best_action);
    assert_eq!(
        pruned.stats,
        SearchStats {
            nodes: 31,
            atomic_actions: 30,
            completed_turns: 26,
            terminal_nodes: 4,
            horizon_leaves: 18,
            no_action_nodes: 0,
            cutoffs: 7,
            ..SearchStats::default()
        }
    );
}
