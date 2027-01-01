//! Iterative deepening under a budget (plan Section 25, Stage D).
//!
//! [`search_iterative`] looks one completed turn ahead, then two, and so on,
//! until it reaches the configured depth, a deeper look could not change who
//! wins, or a [`Budget`] runs out. Each of those looks is a **walk** of the
//! tree.
//!
//! A walk is what [`search`](crate::search()) does, with two differences that
//! change its work and never its answer: the previous walk's action is tried
//! first at the root (see "Choosing the action" in the [`mod@crate::search`]
//! module), and what move ordering has learned is kept. **A walk to depth `d`
//! therefore gives the action and score of `search` to depth `d`**, and the
//! tests hold it to that.
//!
//! The walks use one transposition table, but nothing a walk stored answers a
//! node of the next: a position is stored with the turns that were left there,
//! and one turn deeper the same number is left only where the other side is to
//! move, which is a different position.
//!
//! # Budgets
//!
//! A walk that runs out is abandoned, with every action it applied undone, and
//! the answer is the deepest completed walk's. Nothing is taken from the
//! unfinished one, so an answer is always a fixed-depth answer. The first walk
//! is not limited, so there is always an answer; it is one turn, which is at
//! most three atomic actions, so it is small.
//!
//! With a node budget the search is still a function of its inputs. With a time
//! budget, how deep it gets depends on the machine and the moment (the answer
//! at a given depth does not), so tests and benchmarks use node budgets or
//! fixed depths.

use std::time::{Duration, Instant};

use amalgam_engine::SearchPosition;

use crate::eval::Evaluator;
use crate::search::{
    Depth, Exhausted, SearchConfig, SearchError, SearchResult, SearchStats, Searcher,
};

/// What [`search_iterative`] may spend, beside its depth. The default is no
/// limit. Neither limit stops the first walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Budget {
    /// The most positions to visit, counting every walk.
    pub nodes: Option<u64>,
    /// The longest to search, from the start of the call. The clock is read
    /// only every few positions, so a search can run a moment over.
    pub time: Option<Duration>,
}

/// Why [`search_iterative`] stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// It completed the configured depth.
    Depth,
    /// Looking deeper could not change the outcome: the result is a proven win
    /// or loss, or there is nothing to play. (A deeper walk could at most find
    /// a quicker win, or prefer a losing action that holds out longer.)
    Decided,
    /// The node budget ran out.
    Nodes,
    /// The time budget ran out.
    Time,
}

/// One completed walk of an iterative search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iteration {
    pub depth: Depth,
    /// The action and score `search` to this depth gives. The statistics are
    /// this walk's own.
    pub result: SearchResult,
}

/// The outcome of an iterative search. It carries no times, so that equal
/// inputs with no time budget give equal results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IterativeResult {
    /// Every completed walk, depth 1 first. Never empty.
    pub iterations: Vec<Iteration>,
    pub stopped: Stop,
    /// The work of every walk, an abandoned one included.
    pub stats: SearchStats,
}

impl IterativeResult {
    /// The deepest completed walk: its action and score are the search's.
    pub fn deepest(&self) -> &Iteration {
        self.iterations
            .last()
            .expect("the first walk is never stopped")
    }
}

/// Search `position` one completed turn deep, then two, and so on up to
/// `config.depth`, within `budget`.
///
/// `position` is treated as [`search`](crate::search()) treats it: it may be in
/// the middle of a turn, and it is handed back as it was.
pub fn search_iterative<E: Evaluator + ?Sized>(
    position: &mut SearchPosition<'_>,
    evaluator: &E,
    config: SearchConfig,
    budget: Budget,
) -> Result<IterativeResult, SearchError> {
    // A deadline too far off to be represented is no deadline.
    let deadline = budget
        .time
        .and_then(|time| Instant::now().checked_add(time));
    let mut searcher = Searcher::new(position, evaluator, config)?;
    let mut iterations = Vec::new();
    let mut stats = SearchStats::default();
    let mut depth = Depth::ONE;
    let stopped = loop {
        let result = match searcher.walk(position, depth) {
            Ok(result) => result,
            Err((exhausted, spent)) => {
                stats.add(&spent);
                break match exhausted {
                    Exhausted::Nodes => Stop::Nodes,
                    Exhausted::Time => Stop::Time,
                };
            }
        };
        stats.add(&result.stats);
        // Nothing to play is evaluated the same at every depth, and a result
        // the engine reported holds however much further one looks.
        let decided = result.best_action.is_none() || result.score.is_terminal();
        iterations.push(Iteration { depth, result });
        if decided {
            break Stop::Decided;
        }
        if depth == config.depth {
            break Stop::Depth;
        }
        // The first walk ran free. The budget holds from here.
        searcher.limit(
            budget.nodes.map(|nodes| nodes.saturating_sub(stats.nodes)),
            deadline,
        );
        depth = depth.deeper();
    };
    Ok(IterativeResult {
        iterations,
        stopped,
        stats,
    })
}
