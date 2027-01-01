//! The driver that lets a front end play the bot: the layer above `amalgam-ai`
//! and `amalgam-client`, and the one place that knows both (`AGENTS.md`, "A
//! front end drives a bot; it does not contain one").
//!
//! It has two halves so that a front end can search away from its own thread:
//! [`choose`] only reads a position, and [`play_turn`] plays through a client.
//! Each has a `_within` form that also takes a [`Budget`], which is how a front
//! end bounds the time a choice takes. It never resigns: it can only apply an
//! engine `Action`, and resignation is not one.

use std::fmt;

use amalgam_ai::{search_iterative, BasicEvaluator, SearchConfig};
use amalgam_client::{EngineClient, EngineError};
use amalgam_engine::{Action, Board, GameState, Phase, Rules, SearchPosition, SearchPositionError};

pub use amalgam_ai::{Budget, Depth, IterativeResult, Stop};
pub use amalgam_strategy::{Strategist, TurnChoice};

/// The depth, in completed turns, that a front end's bot searches unless told
/// otherwise. A placeholder until there are named levels.
pub const DEFAULT_DEPTH: u32 = 2;

/// The action the bot would play for the side to move in `state`, looking
/// `depth` completed turns ahead, or `None` if that side has no legal action.
///
/// `state` is searched under the standard rules and board. It may be in the
/// middle of a turn. One that is not being played -- in setup, or finished -- is
/// an error.
pub fn choose(state: &GameState, depth: Depth) -> Result<Option<Action>, SearchPositionError> {
    let found = choose_within(state, depth, Budget::default())?;
    Ok(found.deepest().result.best_action.clone())
}

/// [`choose`], deepening until `depth` or until `budget` runs out, whichever is
/// first; the first turn ahead is searched whatever the budget. The deepest walk
/// of the result holds the action and how far the bot looked to choose it.
pub fn choose_within(
    state: &GameState,
    depth: Depth,
    budget: Budget,
) -> Result<IterativeResult, SearchPositionError> {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut position = SearchPosition::new(state, &rules, &board)?;
    Ok(search_iterative(
        &mut position,
        &BasicEvaluator::default(),
        SearchConfig::new(depth),
        budget,
    )
    .expect("a SearchPosition starts from a position that is being played"))
}

/// One action the bot played, and the search that chose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub action: Action,
    pub search: IterativeResult,
}

/// Why [`play_turn`] stopped before the turn was over.
#[derive(Debug)]
pub enum DriveError {
    /// The position cannot be searched.
    Position(SearchPositionError),
    /// The client did not accept the chosen action.
    Client(EngineError),
}

impl fmt::Display for DriveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DriveError::Position(error) => write!(f, "cannot search this position: {error:?}"),
            DriveError::Client(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for DriveError {}

/// Play what is left of the current turn through `engine`, for whichever side is
/// to move: choose, apply, and again until the other side is to move or the game
/// is over. Returns the actions played, in order; none means the side to move
/// had no legal action.
///
/// Each action is searched from a fresh `snapshot()` and goes back through the
/// client, so it meets the checks a person's action does. On an error, the
/// actions already applied stay applied.
pub fn play_turn(engine: &mut dyn EngineClient, depth: Depth) -> Result<Vec<Action>, DriveError> {
    let played = play_turn_within(engine, depth, Budget::default())?;
    Ok(played.into_iter().map(|played| played.action).collect())
}

/// [`play_turn`], choosing each action with [`choose_within`]. The budget is for
/// each action, not for the turn.
pub fn play_turn_within(
    engine: &mut dyn EngineClient,
    depth: Depth,
    budget: Budget,
) -> Result<Vec<Played>, DriveError> {
    let mut state = engine.snapshot();
    let side = state.current_side();
    let mut played = Vec::new();
    loop {
        let search = choose_within(&state, depth, budget).map_err(DriveError::Position)?;
        let Some(action) = search.deepest().result.best_action.clone() else {
            break;
        };
        engine
            .apply_engine_action(action.clone())
            .map_err(DriveError::Client)?;
        played.push(Played { action, search });
        state = engine.snapshot();
        // A win leaves the side to move as it was, so ask about both.
        if state.phase() != Phase::Playing || state.current_side() != side {
            break;
        }
    }
    Ok(played)
}

/// Play a whole turn with the planning bot (`amalgam-strategy`) through
/// `engine`, for whichever side is to move. `bot` remembers each side's plans
/// between calls. `None` means it had nothing to play: it takes a game in play,
/// at the start of a turn.
pub fn play_planned_turn(
    engine: &mut dyn EngineClient,
    bot: &mut Strategist,
) -> Result<Option<TurnChoice>, DriveError> {
    let choice = bot.choose_turn(&engine.snapshot(), &Rules::standard(), &Board::standard());
    if choice.actions.is_empty() {
        return Ok(None);
    }
    for action in &choice.actions {
        engine
            .apply_engine_action(action.clone())
            .map_err(DriveError::Client)?;
    }
    Ok(Some(choice))
}
