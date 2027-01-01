//! Baseline game-tree search over `amalgam-engine`'s
//! [`SearchPosition`](amalgam_engine::SearchPosition).
//!
//! Three pieces, each a layer of its own (plan Sections 12 and 15): a score
//! convention ([`score`]), a deliberately simple evaluator ([`eval`]) and a
//! fixed-root-perspective alpha-beta search ([`mod@search`]) that tries likely
//! cutoffs first and remembers positions in a transposition table ([`table`]).
//! [`iterative`] runs that search depth by depth under a node or time budget.
//! The engine remains
//! the only authority on the rules: this crate lists a position's actions with
//! `SearchPosition::list_legal_actions`, moves with `apply_listed`/`undo`, takes
//! winners from the engine's own result and holds no legality code of its own.
//!
//! What a search means -- the perspective every score is from, the depth unit,
//! what happens at a position with no legal action -- is decided in
//! `AGENTS.md` ("Multi-stage search semantics" and "`amalgam-ai`"), and
//! written out next to the code that implements it in each module.
//!
//! Deliberately not here, because it belongs to a later gate: any pruning other
//! than alpha-beta.

#![forbid(unsafe_code)]

pub mod eval;
pub mod iterative;
mod order;
pub mod score;
pub mod search;
pub mod table;

pub use eval::{BasicEvaluator, Breakdown, Evaluator, Weights};
pub use iterative::{search_iterative, Budget, Iteration, IterativeResult, Stop};
pub use score::{Evaluation, Score, ScoreKind};
pub use search::{
    search, Depth, MoveOrder, Pruning, SearchConfig, SearchError, SearchResult, SearchStats,
};
pub use table::TableSize;
