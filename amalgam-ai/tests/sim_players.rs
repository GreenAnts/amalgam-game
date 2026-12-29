//! The search driving the headless simulator: a `Player` whose choice is a
//! search, played through `amalgam_sim::run_match` against other players.
//!
//! `SearchPlayer` is defined here, in the test, on purpose. The dependency
//! diagram in `AGENTS.md` has `amalgam-ai` and `amalgam-sim` as siblings over the
//! engine, so a production type implementing the simulator's `Player` trait with
//! a search would make one depend on the other, and the bot interface is
//! deliberately a plain function (`search`) that whatever sits above both -- a
//! self-play harness, a front end -- wraps in the trait it needs. This is that
//! wrapper, small enough to read at a glance, and what it shows is what that
//! layer relies on: the search's action is always one the engine listed, whole
//! matches played with it are legal from the first action to the last, they are
//! reproducible, and a bot that is shown a win takes it.
//!
//! The legality is structural twice over. A `Player` answers with an *index* into
//! the legal actions the match runner computed, so the wrapper has to find the
//! search's action in that list -- and fails the test if it is not there -- and
//! the runner then applies it through `turn::apply_action`, which rejects what is
//! not legal. Neither check is the search's own.

mod common;

use amalgam_ai::{search, BasicEvaluator, Depth, Evaluator, Pruning, SearchConfig, SearchStats};
use amalgam_engine::{Action, Board, GameState, Phase, Rules, SearchPosition, Side, WinMethod};
use amalgam_scenarios::load_named;
use amalgam_sim::{
    run_match, FirstLegalPlayer, MatchConfig, MatchOutcome, MatchResult, Player, RandomPlayer,
};

use common::PieceCount;

/// A player that asks the search.
struct SearchPlayer {
    depth: Depth,
    pruning: Pruning,
    evaluator: Box<dyn Evaluator>,
    decisions: u32,
    work: SearchStats,
}

impl SearchPlayer {
    fn new(depth: u32, evaluator: Box<dyn Evaluator>) -> Self {
        SearchPlayer {
            depth: Depth::new(depth).expect("a depth of at least one turn"),
            pruning: Pruning::AlphaBeta,
            evaluator,
            decisions: 0,
            work: SearchStats::default(),
        }
    }
}

impl Player for SearchPlayer {
    fn choose_action(
        &mut self,
        state: &GameState,
        rules: &Rules,
        board: &Board,
        legal_actions: &[Action],
    ) -> usize {
        let mut position = SearchPosition::new(state, rules, board)
            .expect("the runner only asks about positions that are being played");
        let config = SearchConfig {
            pruning: self.pruning,
            ..SearchConfig::new(self.depth)
        };
        let result = search(&mut position, self.evaluator.as_ref(), config)
            .expect("a playing position can be searched");
        self.decisions += 1;
        self.work.nodes += result.stats.nodes;
        let best = result
            .best_action
            .expect("the runner only asks when something is legal");
        legal_actions
            .iter()
            .position(|action| *action == best)
            .unwrap_or_else(|| panic!("the search chose {best:?}, which the engine did not list"))
    }

    fn name(&self) -> String {
        format!("SearchPlayer(depth {})", self.depth.get())
    }
}

fn load(name: &str, rules: &Rules, board: &Board) -> GameState {
    load_named(name)
        .unwrap_or_else(|err| panic!("{name} failed to load: {err}"))
        .to_game_state_with_rules(board, rules)
        .unwrap_or_else(|err| panic!("{name} is not a valid position: {err}"))
}

fn play(
    state: GameState,
    rules: &Rules,
    board: &Board,
    square: &mut dyn Player,
    circle: &mut dyn Player,
    max_atomic_actions: u32,
) -> MatchResult {
    let config = MatchConfig {
        max_atomic_actions,
        record_history: true,
    };
    run_match(board, rules, state, square, circle, &config).expect("a playing position")
}

/// A bot that is shown a win takes it, at once: Square's Void is a step from the
/// goal, and the first action played ends the game.
#[test]
fn a_search_player_takes_a_win_it_is_shown() {
    let rules = Rules::standard();
    let board = Board::standard();
    let state = load("tactic_goal_step", &rules, &board);

    let mut square = SearchPlayer::new(2, Box::new(BasicEvaluator::default()));
    let mut circle = FirstLegalPlayer;
    let result = play(state, &rules, &board, &mut square, &mut circle, 50);

    match result.outcome {
        MatchOutcome::Decisive(win) => {
            assert_eq!(win.winner, Side::Square);
            assert_eq!(win.method, WinMethod::ReachedGoal);
        }
        other => panic!("expected a win, got {other:?}"),
    }
    assert_eq!(result.atomic_actions_played, 1);
    assert_eq!(square.decisions, 1);
}

/// The longest turn, played by the runner one decision at a time: each decision
/// is a search from a different stage of the same turn, and together they are a
/// Move, a Launch and a Fire that win the game without Circle ever moving.
#[test]
fn a_search_player_plays_a_whole_three_action_turn() {
    let rules = Rules::standard();
    let board = Board::standard();
    let state = load("tactic_launch_chain", &rules, &board);

    let mut square = SearchPlayer::new(1, Box::new(PieceCount));
    // Circle is never asked: if it were, this one would play the first legal
    // action and the game would not end the way it does.
    let mut circle = FirstLegalPlayer;
    let result = play(state, &rules, &board, &mut square, &mut circle, 50);

    match result.outcome {
        MatchOutcome::Decisive(win) => {
            assert_eq!(win.winner, Side::Square);
            assert_eq!(win.method, WinMethod::Elimination);
        }
        other => panic!("expected a win, got {other:?}"),
    }
    assert_eq!(result.atomic_actions_played, 3);
    assert_eq!(square.decisions, 3);
    assert_eq!(result.rounds_advanced, 0, "Circle never took a turn");
    let history = result.history.expect("history was asked for");
    assert_eq!(history.len(), 1, "one strategic turn: {history:?}");
    assert_eq!(result.final_state.phase(), Phase::GameOver);
}

/// Two search players from a position with room to play: every action is legal
/// (the runner would refuse it otherwise), the match ends, and playing it again
/// gives the same game, action for action -- the search is deterministic, so a
/// match between deterministic players is a function of the position and the
/// players alone.
#[test]
fn a_match_between_search_players_is_legal_and_reproducible() {
    let rules = Rules::standard();
    let board = Board::standard();

    let mut played = Vec::new();
    for name in [
        "tactic_goal_progress",
        "tactic_swap_capture",
        "tactic_forced_defense",
    ] {
        let mut runs: Vec<MatchResult> = Vec::new();
        for _ in 0..2 {
            let state = load(name, &rules, &board);
            let mut square = SearchPlayer::new(2, Box::new(BasicEvaluator::default()));
            let mut circle = SearchPlayer::new(1, Box::new(PieceCount));
            runs.push(play(state, &rules, &board, &mut square, &mut circle, 120));
        }
        let (first, second) = (&runs[0], &runs[1]);
        assert!(
            matches!(
                first.outcome,
                MatchOutcome::Decisive(_) | MatchOutcome::AtomicActionLimitReached
            ),
            "{name}: {:?}",
            first.outcome
        );
        assert_eq!(first.outcome, second.outcome, "{name}");
        assert_eq!(
            first.atomic_actions_played, second.atomic_actions_played,
            "{name}"
        );
        assert_eq!(first.history, second.history, "{name}");
        assert_eq!(
            first.final_state.position_hash(),
            second.final_state.position_hash(),
            "{name}"
        );
        assert!(
            first.atomic_actions_played > 1,
            "{name}: nothing was played"
        );
        played.push((name, first.atomic_actions_played, first.outcome));
    }
    eprintln!("{played:#?}");
}

/// Real openings, which the tactical fixtures are not: the search against a
/// seeded random player from the standard scenario, a bounded number of actions.
/// What this is for is the variety -- an opening has every kind of action in it,
/// and the search sees positions nothing else here does -- so that "the chosen
/// action is always one the engine listed" is checked beyond tiny positions.
///
/// (The `standard` scenario is a placeholder layout, so nothing about it is
/// asserted but what holds of any position: the match is legal, bounded and
/// reproducible.)
#[test]
fn the_search_plays_legal_actions_from_the_standard_opening() {
    let rules = Rules::standard();
    let board = Board::standard();

    for seed in [11, 12] {
        let mut results: Vec<MatchResult> = Vec::new();
        for _ in 0..2 {
            let state = load("standard", &rules, &board);
            let mut square = SearchPlayer::new(1, Box::new(BasicEvaluator::default()));
            let mut circle = RandomPlayer::new(seed);
            let result = play(state, &rules, &board, &mut square, &mut circle, 60);
            assert!(
                square.decisions > 5,
                "the search was hardly asked: {}",
                square.decisions
            );
            results.push(result);
        }
        let (first, second) = (&results[0], &results[1]);
        assert_eq!(first.history, second.history, "seed {seed}");
        assert_eq!(
            first.atomic_actions_played, second.atomic_actions_played,
            "seed {seed}"
        );
        assert_eq!(
            first.final_state.position_hash(),
            second.final_state.position_hash(),
            "seed {seed}"
        );
    }
}
