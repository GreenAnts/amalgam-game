//! The driver that lets a front end play the bot: the layer above `amalgam-ai`
//! and `amalgam-client`, and the one place that knows both (`AGENTS.md`, "A
//! front end drives a bot; it does not contain one").
//!
//! It has two halves so that a front end can search away from its own thread:
//! [`choose`] only reads a position, and [`play_turn`] plays through a client.
//! It never resigns: it can only apply an engine `Action`, and resignation is
//! not one.

use std::fmt;

use amalgam_ai::{search, BasicEvaluator, SearchConfig};
use amalgam_client::{EngineClient, EngineError};
use amalgam_engine::{Action, Board, GameState, Phase, Rules, SearchPosition, SearchPositionError};

pub use amalgam_ai::Depth;

/// The action the bot would play for the side to move in `state`, looking
/// `depth` completed turns ahead, or `None` if that side has no legal action.
///
/// `state` is searched under the standard rules and board. It may be in the
/// middle of a turn. One that is not being played -- in setup, or finished -- is
/// an error.
pub fn choose(state: &GameState, depth: Depth) -> Result<Option<Action>, SearchPositionError> {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut position = SearchPosition::new(state, &rules, &board)?;
    let result = search(
        &mut position,
        &BasicEvaluator::default(),
        SearchConfig::new(depth),
    )
    .expect("a SearchPosition starts from a position that is being played");
    Ok(result.best_action)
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
    let mut state = engine.snapshot();
    let side = state.current_side();
    let mut played = Vec::new();
    while let Some(action) = choose(&state, depth).map_err(DriveError::Position)? {
        engine
            .apply_engine_action(action.clone())
            .map_err(DriveError::Client)?;
        played.push(action);
        state = engine.snapshot();
        // A win leaves the side to move as it was, so ask about both.
        if state.phase() != Phase::Playing || state.current_side() != side {
            break;
        }
    }
    Ok(played)
}
