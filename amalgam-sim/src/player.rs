//! The "Bot boundary" from `AMALGAM_AI_IMPLEMENTATION_PLAN.md` Section 17:
//! a player only ever chooses among actions the engine itself already
//! enumerated as legal. It never calls `turn::legal_actions` itself and
//! never constructs an `Action` from scratch -- that stays
//! [`crate::run_match`]'s job, so there is exactly one place in this
//! crate that talks to the engine's action-enumeration boundary (see
//! `AGENTS.md`'s note on `turn::legal_actions` being the one function
//! client code should call).

use amalgam_engine::turn::Action;
use amalgam_engine::{Board, GameState, Rules};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use std::collections::VecDeque;

/// Chooses one action from the legal actions available to the side to
/// move. Implementations receive the exact `&[Action]` the match runner
/// already computed and return an index into it -- never a freestanding
/// `Action` -- so "the chosen action really was one the engine enumerated"
/// is structural, not a convention every implementation has to remember,
/// and so choosing never requires cloning a potentially-rich `Action`
/// value (some variants, `Launch` in particular, carry real payloads).
///
/// A returned index outside `0..legal_actions.len()` is a bug in the
/// `Player`, not a recoverable in-game situation: [`crate::run_match`]
/// panics on it rather than silently substituting a different action,
/// since doing that would make the game's real move sequence not match
/// what the `Player` "intended," which would quietly corrupt exactly the
/// reproducibility this crate exists to provide.
pub trait Player {
    fn choose_action(
        &mut self,
        state: &GameState,
        rules: &Rules,
        board: &Board,
        legal_actions: &[Action],
    ) -> usize;

    /// Short, human-readable label for diagnostics (match summaries,
    /// benchmark output). Purely descriptive, never load-bearing gameplay.
    fn name(&self) -> String {
        "unnamed player".to_owned()
    }
}

/// Picks uniformly among the legal actions at every decision point.
///
/// Deterministic given its seed: the same seed reproduces the same game
/// against the same opponent from the same start, which is what makes
/// this usable for reproducible bulk self-play (see [`crate::run_batch`]),
/// not just one-off randomness.
pub struct RandomPlayer {
    rng: ChaCha8Rng,
}

impl RandomPlayer {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
        }
    }
}

impl Player for RandomPlayer {
    fn choose_action(
        &mut self,
        _state: &GameState,
        _rules: &Rules,
        _board: &Board,
        legal_actions: &[Action],
    ) -> usize {
        self.rng.gen_range(0..legal_actions.len())
    }

    fn name(&self) -> String {
        "RandomPlayer".to_owned()
    }
}

/// Always plays the first action in the engine's own deterministic sort
/// order (`turn::legal_actions` returns a sorted `Vec`; `Action` derives
/// `Ord` precisely to make that sort well-defined -- see `turn.rs`).
/// Deterministic and intentionally weak: a real, engine-legal move
/// without needing a seeded RNG, useful as a trivial baseline opponent and
/// in tests that just need *a* legal move to happen.
#[derive(Debug, Default, Clone, Copy)]
pub struct FirstLegalPlayer;

impl Player for FirstLegalPlayer {
    fn choose_action(
        &mut self,
        _state: &GameState,
        _rules: &Rules,
        _board: &Board,
        _legal_actions: &[Action],
    ) -> usize {
        0
    }

    fn name(&self) -> String {
        "FirstLegalPlayer".to_owned()
    }
}

/// Plays back a fixed, pre-chosen sequence of actions, one per decision
/// point -- matched against the *current* legal actions by equality
/// rather than replayed positionally, so a script built from a known-good
/// game (e.g. one of `amalgam-scenarios`' saved-game fixtures, replayed
/// through this crate as a cross-check against how it was originally
/// produced) fails loudly and specifically the moment the position it
/// expects stops matching, instead of silently playing some other,
/// unintended action.
pub struct ScriptedPlayer {
    remaining: VecDeque<Action>,
}

impl ScriptedPlayer {
    pub fn new(script: impl IntoIterator<Item = Action>) -> Self {
        Self {
            remaining: script.into_iter().collect(),
        }
    }
}

impl Player for ScriptedPlayer {
    fn choose_action(
        &mut self,
        _state: &GameState,
        _rules: &Rules,
        _board: &Board,
        legal_actions: &[Action],
    ) -> usize {
        let expected = self.remaining.pop_front().unwrap_or_else(|| {
            panic!(
                "ScriptedPlayer's script ran out of actions but the match asked for another decision"
            )
        });
        legal_actions
            .iter()
            .position(|candidate| *candidate == expected)
            .unwrap_or_else(|| {
                panic!(
                    "ScriptedPlayer's next scripted action is not currently legal -- \
                     script and position have diverged: {expected:?}"
                )
            })
    }

    fn name(&self) -> String {
        "ScriptedPlayer".to_owned()
    }
}
