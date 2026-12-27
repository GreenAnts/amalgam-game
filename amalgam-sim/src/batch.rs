//! Bulk self-play on top of [`run_match`]. Deliberately narrow: this
//! covers the one concrete case needed today -- N independent
//! `RandomPlayer`-vs-`RandomPlayer` games from one starting position,
//! reproducible from a single seed -- not a fully generic batch-running
//! framework. Anything more exotic (asymmetric pairings, varying start
//! positions per game, future search-bot self-play) is a straightforward
//! loop over [`run_match`] itself; building a generic framework for that
//! now, before anything needs it, would be exactly the premature
//! abstraction `AGENTS.md`'s Mission section warns against.

use crate::match_runner::{run_match, MatchConfig, MatchError, MatchOutcome, MatchResult};
use crate::player::RandomPlayer;
use amalgam_engine::{Board, GameState, Phase, Rules, Side, WinMethod};
use rand::{RngCore, SeedableRng};
use rand_chacha::ChaCha8Rng;
use std::time::Duration;

/// Aggregate statistics over a batch of matches.
///
/// Deliberately does not retain every `MatchResult` -- doing so would
/// make a batch of thousands of games hold thousands of full
/// `GameState`s (and, if history recording was on, thousands of notation
/// histories) in memory at once, for no benefit most callers need. Fold
/// in only what's worth keeping by calling [`BatchSummary::record`] from
/// a caller's own loop over [`run_match`], or use [`run_batch`] when
/// these tallies are enough on their own.
#[derive(Debug, Clone, Default)]
pub struct BatchSummary {
    pub games_played: u32,
    pub square_wins: u32,
    pub circle_wins: u32,
    pub wins_by_goal: u32,
    pub wins_by_elimination: u32,
    pub atomic_action_limit_reached: u32,
    pub no_legal_actions: u32,
    pub total_atomic_actions: u64,
    pub total_duration: Duration,
}

impl BatchSummary {
    /// Folds one finished match into the tallies.
    ///
    /// # Panics
    ///
    /// If `result` is a win by resignation. Resignation is for human players
    /// only and no match [`run_match`] plays can end that way -- a `Player`
    /// returns an index into `turn::legal_actions`, and a resignation is not an
    /// `Action` -- so such a result did not come from a simulation. Counting it,
    /// or counting it as some other kind of win, would quietly contaminate the
    /// statistics, so it is refused, and nothing is recorded.
    pub fn record(&mut self, result: &MatchResult) {
        match result.outcome {
            MatchOutcome::Decisive(win) => {
                // The method is checked first so that a refused result leaves
                // the tallies exactly as they were.
                match win.method {
                    WinMethod::ReachedGoal => self.wins_by_goal += 1,
                    WinMethod::Elimination => self.wins_by_elimination += 1,
                    WinMethod::Resignation => panic!(
                        "a resignation is not a simulation result: no Player can resign, so \
                         this MatchResult did not come from run_match (AGENTS.md, \"Resignation \
                         is a result, not an action\")"
                    ),
                }
                match win.winner {
                    Side::Square => self.square_wins += 1,
                    Side::Circle => self.circle_wins += 1,
                }
            }
            MatchOutcome::AtomicActionLimitReached => self.atomic_action_limit_reached += 1,
            MatchOutcome::NoLegalActions => self.no_legal_actions += 1,
        }
        self.games_played += 1;
        self.total_atomic_actions += u64::from(result.atomic_actions_played);
        self.total_duration += result.duration;
    }

    /// Mean atomic actions per game, or `0.0` for an empty batch (rather
    /// than dividing by zero) -- a batch of zero games has no meaningful
    /// average, and `0.0` reads unambiguously as "nothing played" here.
    pub fn mean_atomic_actions(&self) -> f64 {
        if self.games_played == 0 {
            0.0
        } else {
            self.total_atomic_actions as f64 / f64::from(self.games_played)
        }
    }
}

/// Runs `games` independent random-vs-random matches, each starting from
/// a clone of `initial_state`, and folds them into one [`BatchSummary`].
///
/// Reproducible from `master_seed` alone: each game's two `RandomPlayer`s
/// get their own seed, deterministically drawn from a `ChaCha8Rng` seeded
/// with `master_seed` -- so the entire batch, not just one game within
/// it, replays identically given the same seed, starting state, and
/// `amalgam-sim` version.
///
/// `match_config.record_history` is a wasted flag here specifically:
/// `BatchSummary::record` never reads a `MatchResult`'s `history` field,
/// so setting it to `true` for a batch just pays formatting cost for
/// every game and then discards the result. Leave it `false` for
/// `run_batch`; it exists on `MatchConfig` for `run_match` callers who
/// want one game's notation, which a `BatchSummary` has no way to expose
/// per game anyway.
pub fn run_batch(
    board: &Board,
    rules: &Rules,
    initial_state: &GameState,
    games: u32,
    master_seed: u64,
    match_config: &MatchConfig,
) -> Result<BatchSummary, MatchError> {
    if initial_state.phase() != Phase::Playing {
        return Err(MatchError::NotInPlayPhase(initial_state.phase()));
    }

    let mut seed_stream = ChaCha8Rng::seed_from_u64(master_seed);
    let mut summary = BatchSummary::default();

    for _ in 0..games {
        let square_seed = seed_stream.next_u64();
        let circle_seed = seed_stream.next_u64();
        let mut square = RandomPlayer::new(square_seed);
        let mut circle = RandomPlayer::new(circle_seed);

        // Can't actually fail given the phase check above (cloning a
        // Phase::Playing state can't change its phase), but propagating
        // via `?` rather than `.expect(...)` keeps this loop correct if
        // `run_match` ever grows an error condition unrelated to the
        // starting phase, without needing to remember to revisit this site.
        let result = run_match(
            board,
            rules,
            initial_state.clone(),
            &mut square,
            &mut circle,
            match_config,
        )?;
        summary.record(&result);
    }

    Ok(summary)
}
