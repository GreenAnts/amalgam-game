//! Tactical regression positions (plan Section 26 and Task 10): scenario
//! fixtures with a known best action, and the search held to them.
//!
//! The fixtures are `amalgam-scenarios/scenarios/tactic_*.json`, the same format
//! and the same registry as the ability fixtures they extend, so they are
//! reusable as benchmark positions by anything else that wants them. What is
//! *true* of each is stated here, with the working, and no more than is true: the
//! plan asks for tests that "distinguish a known forced result from one preferred
//! move among several equivalent moves" and are not brittle, so each test says
//! which kind its position is --
//!
//! * a **forced** position has exactly one best action (every other action is
//!   strictly worse), and where the result is a win or a loss the test pins it;
//! * an **equivalent** position has a set of actions that are equally best, and
//!   the test pins that set exactly (so a move that should be in it, or should
//!   not, is noticed) while the search may return any of it -- in fact it returns
//!   the first in the engine's order, which is also checked, because a
//!   deterministic root choice is part of what Gate 3 delivers.
//!
//! Heuristic values are never pinned: they move when the evaluator's weights are
//! tuned (Gate 5), and nothing about a tactic depends on them. What is pinned is
//! which actions are best.
//!
//! Every answer is also compared with the independent reference
//! (`common/reference.rs`), with and without pruning, so a tactic is a check of
//! the search against the reference and against a hand-worked truth at once.

mod common;

use amalgam_ai::{
    search, BasicEvaluator, Depth, Evaluator, Pruning, Score, ScoreKind, SearchConfig, SearchResult,
};
use amalgam_engine::abilities::swap::SwapOption;
use amalgam_engine::{
    turn, Action, Board, Coord, GameState, Phase, Rules, SearchPosition, Side, WinMethod,
};
use amalgam_scenarios::{builtin_names, load_named};

use common::reference::minimax;
use common::{describe, PieceCount};

const GOAL_STEP: &str = "tactic_goal_step";
const FIRE_WIN: &str = "tactic_fire_win";
const LAUNCH_CHAIN: &str = "tactic_launch_chain";
const FORCED_DEFENSE: &str = "tactic_forced_defense";
const POISONED_CAPTURE: &str = "tactic_poisoned_capture";
const GOAL_PROGRESS: &str = "tactic_goal_progress";
const SWAP_CAPTURE: &str = "tactic_swap_capture";

/// Every tactical fixture there is, in the order of `builtin_names`.
const ALL: [&str; 7] = [
    GOAL_STEP,
    FIRE_WIN,
    LAUNCH_CHAIN,
    FORCED_DEFENSE,
    POISONED_CAPTURE,
    GOAL_PROGRESS,
    SWAP_CAPTURE,
];

fn standard() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

fn load(name: &str, rules: &Rules, board: &Board) -> GameState {
    load_named(name)
        .unwrap_or_else(|err| panic!("{name} failed to load: {err}"))
        .to_game_state_with_rules(board, rules)
        .unwrap_or_else(|err| panic!("{name} is not a valid position: {err}"))
}

fn config(depth: u32, pruning: Pruning) -> SearchConfig {
    SearchConfig {
        pruning,
        ..SearchConfig::new(Depth::new(depth).expect("a depth of at least one turn"))
    }
}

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

/// What the search and the reference agree on for one position at one depth.
struct Solved {
    state: GameState,
    depth: u32,
    /// The root actions the reference values at the best, in the engine's order.
    optimal: Vec<Action>,
    /// The value of every root action, in the engine's order.
    values: Vec<(Action, Score)>,
    result: SearchResult,
}

impl Solved {
    fn context(&self) -> String {
        format!("depth {}: {}", self.depth, describe(&self.state))
    }

    /// The claim that the best actions are exactly `expected` -- one action for
    /// a forced position, several for an equivalent one -- and that the search
    /// returned the first of them in the engine's order.
    fn assert_best_actions_are(&self, expected: &[Action]) {
        let mut expected = expected.to_vec();
        expected.sort();
        assert_eq!(self.optimal, expected, "{}", self.context());
        assert_eq!(
            self.result.best_action.as_ref(),
            Some(&expected[0]),
            "{}",
            self.context()
        );
    }

    fn value_of(&self, wanted: &Action) -> Score {
        self.values
            .iter()
            .find(|(action, _)| action == wanted)
            .map(|(_, value)| *value)
            .unwrap_or_else(|| panic!("{wanted:?} is not a root action; {}", self.context()))
    }
}

/// Search `state` to `depth`, with and without pruning, and require both to
/// agree with each other and with the reference on the value and the action.
fn solve(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    depth: u32,
) -> Solved {
    let oracle = minimax(state, rules, board, evaluator, depth);
    let mut result = None;
    for pruning in [Pruning::Off, Pruning::AlphaBeta] {
        let found = run(state, rules, board, evaluator, config(depth, pruning));
        let context = format!("{pruning:?}, depth {depth}: {}", describe(state));
        assert_eq!(found.score, oracle.score, "value; {context}");
        assert_eq!(found.best_action, oracle.best_action, "action; {context}");
        result = Some(found);
    }
    let optimal = oracle
        .root_values
        .iter()
        .filter(|(_, value)| *value == oracle.score)
        .map(|(action, _)| action.clone())
        .collect();
    Solved {
        state: state.clone(),
        depth,
        optimal,
        values: oracle.root_values,
        result: result.expect("two searches ran"),
    }
}

/// Both evaluators, for a tactic that does not depend on which: the simple one
/// a hand calculation can follow and the production one.
fn evaluators() -> [(&'static str, Box<dyn Evaluator>); 2] {
    [
        ("piece count", Box::new(PieceCount)),
        ("basic", Box::new(BasicEvaluator::default())),
    ]
}

/// A bot's turn: ask the search for an action, play it through the engine's own
/// transition, and ask again from wherever that leaves the game -- in the middle
/// of the turn, when it is not over -- until the turn has ended. Returns what was
/// played, what each search said before its action, and where it ended.
fn play_one_turn(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    evaluator: &dyn Evaluator,
    depth: u32,
) -> (Vec<Action>, Vec<Score>, GameState) {
    let side = state.current_side();
    let mut state = state.clone();
    let mut played = Vec::new();
    let mut said = Vec::new();
    while state.phase() == Phase::Playing && state.current_side() == side {
        let result = run(
            &state,
            rules,
            board,
            evaluator,
            config(depth, Pruning::AlphaBeta),
        );
        let action = result
            .best_action
            .expect("a side with a turn in progress always has an action");
        turn::apply_action(&mut state, rules, board, side, action.clone())
            .expect("the engine accepts what the search chose");
        played.push(action);
        said.push(result.score);
        assert!(played.len() <= 3, "a turn took more than three actions");
    }
    (played, said, state)
}

// ---------------------------------------------------------------------------
// Immediate wins.
// ---------------------------------------------------------------------------

/// Square's Void is one step from Square's goal at (0,6): the step onto it wins
/// on the spot, and nothing else does -- the other fifteen actions (the Void's
/// seven other steps, the Ruby's eight) leave the game going. A forced position:
/// the one best action, a win one action away, at every depth.
#[test]
fn a_step_onto_the_goal_is_played() {
    let (rules, board) = standard();
    let state = load(GOAL_STEP, &rules, &board);
    for (name, evaluator) in evaluators() {
        for depth in 1..=3 {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(&[step((0, 5), (0, 6))]);
            assert_eq!(
                solved.result.score.kind(),
                ScoreKind::Win { in_actions: 1 },
                "{name}; {}",
                solved.context()
            );
        }
    }
}

/// Two Rubies side by side at (0,0) and (1,0), and Circle's only piece, a Pearl,
/// at (3,3). The Rubies Fire along a line through the pair; the line through
/// (1,1) and (2,2) reaches (3,3), and the Ruby at (1,0) can step to (1,1) to
/// stand on it with the other one -- no other step makes a pair on that line. So
/// the turn is a Move and then a Fire that eliminates Circle's last piece: a win
/// two actions away, in one turn, and the Move that begins it is the only first
/// action that wins.
///
/// The turn is then played the way a bot would play it, one search per action,
/// the second from the middle of the turn: the win is two actions away, then one.
#[test]
fn a_win_that_takes_two_actions_in_one_turn_is_found_and_played() {
    let (rules, board) = standard();
    let state = load(FIRE_WIN, &rules, &board);
    for (name, evaluator) in evaluators() {
        for depth in 1..=3 {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(&[step((1, 0), (1, 1))]);
            assert_eq!(
                solved.result.score.kind(),
                ScoreKind::Win { in_actions: 2 },
                "{name}; {}",
                solved.context()
            );
        }

        let (played, said, end) = play_one_turn(&state, &rules, &board, evaluator.as_ref(), 1);
        assert_eq!(played.len(), 2, "{name}");
        assert_eq!(played[0], step((1, 0), (1, 1)), "{name}");
        assert!(
            matches!(played[1], Action::Fire(_)),
            "{name}: {:?}",
            played[1]
        );
        assert_eq!(said, [Score::win_in(2), Score::win_in(1)], "{name}");
        assert_eq!(end.phase(), Phase::GameOver);
        let result = end.last_win().expect("the game ended with a result");
        assert_eq!(result.winner, Side::Square);
        assert_eq!(result.method, WinMethod::Elimination);
    }
}

/// The longest turn there is. Square has a pair of Jades at (0,0) and (1,0) and
/// a Ruby at (3,0): the Ruby steps to (2,0), the square just beyond the pair,
/// which makes a Launch available; it is launched back through the pair to
/// (-3,0), where it stands next to the second Ruby at (-4,1), which makes a Fire
/// available along the diagonal to Circle's only piece, the Pearl at (0,-3); and
/// the Fire takes it. Three actions, one turn deep, and nothing else wins: a win
/// three actions away, in the very first turn, found at depth one and played out
/// one search at a time from each stage of the turn.
///
/// This is the position that makes the multi-stage rule matter. A search that
/// counted atomic actions as turns would need depth three to see this win; one
/// that flipped perspective at every action would score the Launch from the wrong
/// side. (`search_vs_reference.rs` and `reference_oracle.rs` work the same
/// position out from the other direction.)
#[test]
fn a_win_that_takes_three_actions_in_one_turn_is_found_and_played() {
    let (rules, board) = standard();
    let state = load(LAUNCH_CHAIN, &rules, &board);
    for (name, evaluator) in evaluators() {
        for depth in 1..=3 {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(&[step((3, 0), (2, 0))]);
            assert_eq!(
                solved.result.score.kind(),
                ScoreKind::Win { in_actions: 3 },
                "{name}; {}",
                solved.context()
            );
        }

        let (played, said, end) = play_one_turn(&state, &rules, &board, evaluator.as_ref(), 1);
        assert_eq!(played.len(), 3, "{name}: {played:?}");
        assert_eq!(played[0], step((3, 0), (2, 0)), "{name}");
        assert!(
            matches!(&played[1], Action::Launch { target, .. } if *target == Coord::new(-3, 0)),
            "{name}: {:?}",
            played[1]
        );
        assert!(
            matches!(played[2], Action::Fire(_)),
            "{name}: {:?}",
            played[2]
        );
        assert_eq!(
            said,
            [Score::win_in(3), Score::win_in(2), Score::win_in(1)],
            "{name}"
        );
        let result = end.last_win().expect("the game ended with a result");
        assert_eq!(result.winner, Side::Square);
        assert_eq!(result.method, WinMethod::Elimination);
    }
}

// ---------------------------------------------------------------------------
// Forced defense, and a trap.
// ---------------------------------------------------------------------------

/// Circle's Void at (0,-5) is one step from Circle's goal at (0,-6), and Square
/// is to move. Square has two Rubies: one at (-6,2), which can take Circle's Pearl
/// at (-8,3) by stepping to (-7,2) or (-7,3), and one at (0,-3), which can take
/// the Void by stepping to (-1,-4), (0,-4) or (1,-4). Taking the Pearl is a piece
/// won; and the Void steps onto the goal next move. Only taking the Void defends.
///
/// With one turn in view the two captures look the same to a piece-counting
/// evaluator, ten points each, and the engine lists the Pearl's captor first, so
/// the search takes the Pearl and walks into the loss. With the reply in view the
/// thirteen actions that do not take the Void are all a loss in two actions (the
/// Void's step), and the best are exactly the three that do. (The production
/// evaluator values the Void above a gem, so it takes the Void even at depth one;
/// that is a fact about its weights, so it is not asserted here.)
#[test]
fn a_forced_defense_is_found_once_the_reply_is_in_view() {
    let (rules, board) = standard();
    let state = load(FORCED_DEFENSE, &rules, &board);
    let pearl_captures = [step((-6, 2), (-7, 2)), step((-6, 2), (-7, 3))];
    let void_captures = [
        step((0, -3), (-1, -4)),
        step((0, -3), (0, -4)),
        step((0, -3), (1, -4)),
    ];

    // One turn, counting pieces: the five captures tie, and the first listed is
    // the Pearl's -- the mistake.
    let shallow = solve(&state, &rules, &board, &PieceCount, 1);
    let all_captures: Vec<Action> = pearl_captures
        .iter()
        .chain(&void_captures)
        .cloned()
        .collect();
    shallow.assert_best_actions_are(&all_captures);
    assert_eq!(shallow.result.best_action, Some(pearl_captures[0].clone()));

    // The mistake is a loss in two actions, which is what a second turn shows.
    for depth in 2..=3 {
        for (name, evaluator) in evaluators() {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(&void_captures);
            assert!(
                matches!(solved.result.score.kind(), ScoreKind::Heuristic(_)),
                "{name}: the defense holds, so no result is in sight; {}",
                solved.context()
            );
            for (action, value) in &solved.values {
                if !void_captures.contains(action) {
                    assert_eq!(
                        *value,
                        Score::loss_in(2),
                        "{name}: {action:?} does not stop the Void; {}",
                        solved.context()
                    );
                }
            }
        }
    }
}

/// A Square Ruby at (0,0) faces a Circle Pearl at (2,0) with a Circle Ruby behind
/// it at (3,0), and a piece that arrives next to an enemy takes it. Stepping to
/// (1,-1), (1,0) or (1,1) takes the Pearl -- and the Ruby behind it takes the
/// Ruby back, leaving Square with nothing: a loss in two actions. Stepping to
/// (0,-1) or (0,1) is no better, because the Pearl then steps next to the Ruby.
/// Only the three steps out of reach, (-1,-1), (-1,0) and (-1,1), do not lose.
///
/// So the capture is the best-looking action at one turn (an even trade of one
/// piece for one, against a piece down) and the worst once the reply is seen,
/// where it is the retreats that are best -- three equivalent actions, all of
/// them a piece down, in either evaluator.
#[test]
fn a_capture_that_loses_the_piece_back_is_declined_once_the_reply_is_in_view() {
    let (rules, board) = standard();
    let state = load(POISONED_CAPTURE, &rules, &board);
    let captures = [
        step((0, 0), (1, -1)),
        step((0, 0), (1, 0)),
        step((0, 0), (1, 1)),
    ];
    let retreats = [
        step((0, 0), (-1, -1)),
        step((0, 0), (-1, 0)),
        step((0, 0), (-1, 1)),
    ];

    // At one turn the captures are the best, with either evaluator.
    for (_, evaluator) in evaluators() {
        let shallow = solve(&state, &rules, &board, evaluator.as_ref(), 1);
        shallow.assert_best_actions_are(&captures);
    }

    for depth in 2..=3 {
        for (name, evaluator) in evaluators() {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(&retreats);
            for action in captures
                .iter()
                .chain(&[step((0, 0), (0, -1)), step((0, 0), (0, 1))])
            {
                assert_eq!(
                    solved.value_of(action),
                    Score::loss_in(2),
                    "{name}: {action:?}; {}",
                    solved.context()
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Quiet positions: goal progress, and a swap.
// ---------------------------------------------------------------------------

/// Nothing can be taken and nothing is forced: each Void is eight steps from its
/// goal, a Ruby apiece is out of everything's reach, and the position is its own
/// image under a half turn about the centre. The evaluator's one positional idea
/// is the Void's distance to its goal, so the plan is to advance it: the Void at
/// (2,-2) is eight steps (by Chebyshev distance) from (0,6), and exactly three of
/// its steps -- to (1,-1), (2,-1) and (3,-1) -- make it seven. Those three are
/// equivalent and best; the search takes the first in the engine's order.
///
/// Only the production evaluator knows about goals, so only it is asked.
#[test]
fn with_nothing_to_take_the_void_advances_toward_its_goal() {
    let (rules, board) = standard();
    let state = load(GOAL_PROGRESS, &rules, &board);
    let advances = [
        step((2, -2), (1, -1)),
        step((2, -2), (2, -1)),
        step((2, -2), (3, -1)),
    ];
    for depth in 1..=3 {
        let solved = solve(&state, &rules, &board, &BasicEvaluator::default(), depth);
        solved.assert_best_actions_are(&advances);
        assert!(
            matches!(solved.result.score.kind(), ScoreKind::Heuristic(_)),
            "{}",
            solved.context()
        );
    }
}

/// A Portal can swap with a friendly piece standing on a golden coordinate,
/// wherever it is, and the piece that lands on the Portal's square attacks from
/// there. Square's Portal at (6,6) and its Ruby at (0,0), a golden coordinate,
/// can trade places, which puts the Ruby at (6,6) beside Circle's Pearl at (7,5):
/// it takes it on arrival. No step reaches that far (a Portal takes nothing that
/// is not a Portal), so the Swap is the only action that takes anything, and the
/// one best action. Not a win -- Circle has a second piece -- so what is pinned is
/// which action, not a result.
#[test]
fn a_swap_that_takes_a_piece_no_step_can_reach_is_played() {
    let (rules, board) = standard();
    let state = load(SWAP_CAPTURE, &rules, &board);
    let swap = Action::Swap(SwapOption {
        initiator: Coord::new(6, 6),
        partner: Coord::new(0, 0),
    });
    for (name, evaluator) in evaluators() {
        for depth in 1..=3 {
            let solved = solve(&state, &rules, &board, evaluator.as_ref(), depth);
            solved.assert_best_actions_are(std::slice::from_ref(&swap));
            assert!(
                matches!(solved.result.score.kind(), ScoreKind::Heuristic(_)),
                "{name}; {}",
                solved.context()
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The set of fixtures.
// ---------------------------------------------------------------------------

/// `builtin_names` is a hand-maintained list, and so is `ALL` here: a tactical
/// fixture added to the one and not the other would be a position nobody tests
/// (or a test for a position nobody can load). They must be the same set.
#[test]
fn every_tactical_fixture_has_a_test_and_every_test_a_fixture() {
    let registered: Vec<&str> = builtin_names()
        .into_iter()
        .filter(|name| name.starts_with("tactic_"))
        .collect();
    assert_eq!(registered, ALL);

    let (rules, board) = standard();
    for name in ALL {
        let state = load(name, &rules, &board);
        assert_eq!(state.phase(), Phase::Playing, "{name}");
        assert_eq!(
            state.turn().stage,
            amalgam_engine::TurnStage::Start,
            "{name}"
        );
        assert!(
            !turn::legal_actions(&state, &rules, &board, state.current_side()).is_empty(),
            "{name} has nothing to play"
        );
    }
}
