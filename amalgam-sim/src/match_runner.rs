//! The single-match primitive. [`run_batch`](crate::run_batch) is built on
//! top of this, not the other way around, so anything wanting a
//! configuration `run_batch` doesn't expose can just call [`run_match`]
//! itself in a loop.

use crate::player::Player;
use amalgam_engine::{format_history_since, turn, Board, GameState, Phase, Rules, Side, WinResult};
use std::fmt;
use std::time::{Duration, Instant};

/// How a match ended. Every variant is reachable in practice here, not
/// just in theory:
///
/// - `AtomicActionLimitReached` matters because this ruleset has no
///   draw/repetition rule of its own -- only `ReachedGoal` and
///   `Elimination` end a game that is played out (see `amalgam_engine::win`;
///   `Resignation` is for human players only -- no `Player` can choose it, so
///   a match never ends that way) -- so a pair of players,
///   especially two `RandomPlayer`s, is not guaranteed to ever reach either
///   one.
/// - `NoLegalActions` matters because bulk random simulation is exactly
///   the kind of stress test that might surface a position the
///   hand-written engine test suite never happened to construct (a side
///   with pieces left but no legal destination for any of them would hit
///   this rather than panic).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    Decisive(WinResult),
    AtomicActionLimitReached,
    NoLegalActions,
}

/// A match's starting state was not a legal place to start one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchError {
    NotInPlayPhase(Phase),
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MatchError::NotInPlayPhase(phase) => write!(
                f,
                "cannot start a match from a state in {phase:?} -- run_match requires an \
                 already-set-up Phase::Playing position, e.g. one produced by a scenario"
            ),
        }
    }
}

impl std::error::Error for MatchError {}

/// Configuration for one [`run_match`] call.
///
/// `max_atomic_actions` bounds individual atomic actions
/// (`turn::Action` applications), *not* strategic turns -- see
/// `AGENTS.md`'s "State identity and replay" section and
/// `AMALGAM_AI_IMPLEMENTATION_PLAN.md` Section 18 on why those two counts
/// are not interchangeable here. Bounding strategic turns instead could
/// let a single pathological turn apply an unbounded number of chained
/// abilities before the limit was ever checked.
///
/// `6_000` as a default is measured, not a round guess: 20
/// `RandomPlayer`-vs-`RandomPlayer` games from the standard opening
/// (capped at 6,000) resolved decisively 18 times out of 20, with lengths
/// ranging from 2,091 to 5,229 atomic actions (median ~3,514); the other
/// 2 hadn't resolved by 6,000. That covers the observed range with real
/// margin while staying a firm, finite bound -- this ruleset has no
/// draw/repetition rule, so *something* has to stop a pathological
/// pairing (two identical deterministic policies falling into a
/// repeated-position cycle, for instance -- see `amalgam-sim`'s own test
/// suite for a real example of exactly that). The figures come from the
/// placeholder `standard` fixture under the current rules: re-measure
/// them (the same 20 seeds) whenever either changes, since a rules
/// change can shift real game trajectories -- do not assume they still
/// apply. They describe one opening position against one weak policy,
/// not the game in general.
#[derive(Debug, Clone, Copy)]
pub struct MatchConfig {
    pub max_atomic_actions: u32,
    /// Whether to pay the cost of formatting canonical notation for the
    /// whole match into `MatchResult::history`. Off by default: the
    /// formatting itself allocates, and bulk simulation (thousands of
    /// games) shouldn't have to pay for it when only the outcome matters.
    pub record_history: bool,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            max_atomic_actions: 6_000,
            record_history: false,
        }
    }
}

/// The full result of one match.
#[derive(Debug, Clone)]
pub struct MatchResult {
    pub outcome: MatchOutcome,
    /// The position the match ended in. Free to include: `run_match` owns
    /// `state` outright and moves it here rather than cloning it, so this
    /// costs nothing beyond what the match already allocated while
    /// playing.
    pub final_state: GameState,
    pub atomic_actions_played: u32,
    /// How many times `turn_number` advanced during this call -- i.e. how
    /// many times play completed a full round and wrapped back to
    /// `Side::Square` (see `amalgam_engine::turn`'s own doc comment on
    /// `turn_number`). Deliberately not named "turns played": each
    /// increment corresponds to *both* sides having taken a turn, not
    /// one, so a match that ends partway through a round (Square just
    /// moved, Circle hasn't yet) undercounts by exactly that partial
    /// round relative to "total individual side-turns" -- a genuinely
    /// different, larger quantity this field does not attempt to be.
    pub rounds_advanced: u32,
    pub duration: Duration,
    /// Canonical notation covering only what happened *during this call*,
    /// one record per strategic turn -- `None` unless
    /// `MatchConfig::record_history` was set. Deliberately not "the whole
    /// game": `run_match` accepts a `state` that may already carry prior
    /// history (a bot resuming a saved mid-game position, say), and this
    /// field must not silently prepend moves that happened before
    /// `run_match` was ever called. See `run_match`'s own implementation
    /// (`start_history_len`) for how that's kept true rather than merely
    /// asserted.
    pub history: Option<Vec<String>>,
}

/// Plays one match to completion (or to `config.max_atomic_actions`,
/// whichever comes first), alternating decisions between `square` and
/// `circle` according to whichever side `state.current_side()` says is to
/// move.
///
/// `state` must already be `Phase::Playing` -- exactly what
/// `ScenarioDocument::to_game_state`/`to_game_state_with_rules` produce.
/// This function does not drive the setup phase itself: setup placement
/// (`setup::place_gem`) is a different action shape from `turn::Action`
/// entirely, and nothing in this phase's scope needs a bot that plays
/// through setup -- scenarios already exist to start past it. Extend
/// `Player` (or add a sibling trait) for that if a real need for it shows
/// up later; building it speculatively now would be exactly the premature
/// breadth `AGENTS.md`'s Mission section warns against.
///
/// `state` is not required to be freshly built: a bot resuming a saved
/// mid-game position (`SavedGame::to_game_state`/`to_game_state_at`) is a
/// legitimate, expected caller, and its existing history is correctly
/// left out of `MatchResult::history`, which covers only what happens
/// during *this* call -- see that field's doc comment.
pub fn run_match(
    board: &Board,
    rules: &Rules,
    mut state: GameState,
    square: &mut dyn Player,
    circle: &mut dyn Player,
    config: &MatchConfig,
) -> Result<MatchResult, MatchError> {
    if state.phase() != Phase::Playing {
        return Err(MatchError::NotInPlayPhase(state.phase()));
    }

    let start_turn_number = state.turn_number();
    let start_history_len = state.history().len();
    let started_at = Instant::now();
    let mut atomic_actions_played: u32 = 0;

    let outcome = loop {
        if atomic_actions_played >= config.max_atomic_actions {
            break MatchOutcome::AtomicActionLimitReached;
        }

        let side = state.current_side();
        let legal = turn::legal_actions(&state, rules, board, side);
        if legal.is_empty() {
            break MatchOutcome::NoLegalActions;
        }

        let player: &mut dyn Player = match side {
            Side::Square => square,
            Side::Circle => circle,
        };
        let choice = player.choose_action(&state, rules, board, &legal);
        let chosen = legal.get(choice).cloned().unwrap_or_else(|| {
            panic!(
                "{} returned out-of-range action index {choice} ({} legal actions were offered)",
                player.name(),
                legal.len()
            )
        });

        turn::apply_action(&mut state, rules, board, side, chosen)
            .expect("an action returned by turn::legal_actions must apply cleanly");
        atomic_actions_played += 1;

        if state.phase() == Phase::GameOver {
            let win = state
                .last_win()
                .expect("Phase::GameOver must carry a recorded win result");
            break MatchOutcome::Decisive(win);
        }
    };

    let duration = started_at.elapsed();
    let rounds_advanced = state.turn_number().saturating_sub(start_turn_number);
    let history = config
        .record_history
        .then(|| format_history_since(&state, start_history_len));

    Ok(MatchResult {
        outcome,
        final_state: state,
        atomic_actions_played,
        rounds_advanced,
        duration,
        history,
    })
}
