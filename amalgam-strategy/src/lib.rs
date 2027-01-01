//! The planning bot: judgement on top of `amalgam-ai`'s search.
//!
//! Strategy at the root, tactics in the tree. Each turn the bot picks plans
//! (which pieces should stand where), then lets the search choose the moves
//! under an evaluator that rewards progress on those plans. All rules
//! questions go to `amalgam-engine`.

pub mod eval;
pub mod knowledge;
pub mod planner;
pub mod record;
pub mod review;
pub mod setups;
mod strategist;
pub mod text;
pub mod turns;
pub mod wins;

pub use strategist::{Strategist, TurnChoice, DEFAULT_SEARCH};
