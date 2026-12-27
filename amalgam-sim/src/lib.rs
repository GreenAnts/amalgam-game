//! Headless match runner over `amalgam-engine`. A precondition for AI work
//! (`AMALGAM_AI_IMPLEMENTATION_PLAN.md` Section 28), not part of it: this
//! crate knows how to play a legal game to completion given two
//! `Player`s, and nothing about search, evaluation, or learning.
//!
//! The engine remains unaware this crate exists, exactly as it is unaware
//! of `amalgam-scenarios`' JSON or `amalgam-cli`'s notation: `run_match`
//! and `run_batch` are both built entirely on `turn::legal_actions` and
//! `turn::apply_action`, the same authoritative path any other client
//! uses, so nothing here can duplicate or drift from the engine's own
//! rules.

mod batch;
mod match_runner;
mod player;

pub use batch::{run_batch, BatchSummary};
pub use match_runner::{run_match, MatchConfig, MatchError, MatchOutcome, MatchResult};
pub use player::{FirstLegalPlayer, Player, RandomPlayer, ScriptedPlayer};
