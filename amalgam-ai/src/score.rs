//! The score convention: what a number from the search means.
//!
//! # Perspective
//!
//! Every score is from one fixed point of view, **the side to move at the
//! root of the search**: higher is better for that side, whoever is to move at
//! the node the score was computed for. This is the convention the plan and
//! `AGENTS.md` ("Multi-stage search semantics") prefer for the first search,
//! because it is the easiest to audit: nothing is ever negated, a node
//! maximizes when its side to move is the root's side and minimizes otherwise,
//! and a turn that takes several atomic actions needs no special case.
//!
//! # Two bands, and why they cannot overlap
//!
//! A score is either a **heuristic** value ([`Evaluation`]: what an
//! evaluator says about a position nobody has won) or a **terminal** one (the
//! engine reported a winner). Terminal results must dominate heuristic
//! values -- a search that preferred a clever-looking position to a won game
//! would be wrong in the way that matters most -- so the two live in disjoint
//! bands of the same integer line and nothing is compared by anything but
//! `Ord`:
//!
//! ```text
//!   -WIN_BASE        -(WIN_BASE - MAX_DISTANCE)     -Evaluation::MAX   0   +Evaluation::MAX      WIN_BASE - MAX_DISTANCE      WIN_BASE
//!   |-- loss band ---|                              |--- heuristic ----------|                   |------ win band -----------|
//! ```
//!
//! The separation is a property of the types, not of anyone's care: an
//! evaluator can only hand the search an [`Evaluation`], whose constructor
//! saturates inside the heuristic band, so no evaluator -- however badly
//! tuned, or whatever a future learned one outputs -- can produce a value
//! that outranks a result. A compile-time assertion keeps the bands apart if
//! either constant is ever changed.
//!
//! # Distance
//!
//! A terminal score carries its distance: the number of **atomic actions**
//! applied from the root to reach the finished game. A win is worth more the
//! sooner it comes and a loss less the sooner it comes (`win_in(1)` beats
//! `win_in(2)`; `loss_in(2)` beats `loss_in(1)`). Without that a search that
//! sees a forced win has no reason to ever play it -- every move that keeps
//! the win in reach scores alike -- and a lost position has no reason to
//! resist. Distance is counted in atomic actions, not turns: finishing a win
//! with the first action of a turn beats finishing it with the third, which
//! costs nothing and keeps the ordering strict.
//!
//! The distance is relative to the root of one search, so a score is **not**
//! comparable across searches with different roots, and a transposition table
//! (Gate 4) must store terminal scores relative to the node and rebase them
//! when reading them out.
//!
//! The winner is whatever the engine's result says, never inferred from whose
//! turn it was: a win does not change the side to move, and a Launch can move
//! a piece of either side, so the winner is not always the side that acted.

use std::fmt;

/// A heuristic value for a position nobody has won, in the evaluator's own
/// integer units, from one side's perspective: positive is good for that side.
///
/// Always inside `-MAX..=MAX`, strictly below every terminal score (see the
/// module documentation); the only way to build one is [`Evaluation::clamped`],
/// which saturates, so that property cannot be broken by a caller.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Evaluation(i32);

impl Evaluation {
    /// The largest magnitude a heuristic value can have.
    pub const MAX: i32 = 1_000_000;

    /// An even position.
    pub const ZERO: Evaluation = Evaluation(0);

    /// `value`, saturated into `-MAX..=MAX`.
    ///
    /// Saturating rather than panicking on purpose: an out-of-range heuristic
    /// is a tuning problem, not a reason to end a game, and saturation keeps
    /// the one property that matters -- that terminal results stay above every
    /// heuristic -- while keeping the order of everything inside the band.
    /// The argument is `i64` so that a sum of weighted features cannot
    /// overflow before it gets here.
    pub fn clamped(value: i64) -> Self {
        Evaluation(value.clamp(-i64::from(Self::MAX), i64::from(Self::MAX)) as i32)
    }

    /// The value, in `-MAX..=MAX`.
    pub fn get(self) -> i32 {
        self.0
    }
}

impl fmt::Debug for Evaluation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Evaluation({})", self.0)
    }
}

/// What a [`Score`] says, taken apart. See [`Score::kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoreKind {
    /// Nobody has won; the evaluator's opinion.
    Heuristic(Evaluation),
    /// The root's side wins after this many atomic actions from the root.
    Win { in_actions: u32 },
    /// The root's side loses after this many atomic actions from the root.
    Loss { in_actions: u32 },
}

/// The result of a search, or of any node in one: an integer from the
/// root side's perspective, heuristic or terminal. See the module
/// documentation for the convention.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Score(i32);

// The bands must not touch: the nearest terminal score is `WIN_BASE -
// MAX_DISTANCE`, and it has to be strictly above the largest heuristic value.
const _: () = assert!(Score::WIN_BASE - Score::MAX_DISTANCE as i32 > Evaluation::MAX);

impl Score {
    /// What a win is worth before its distance is taken off.
    pub const WIN_BASE: i32 = 10_000_000;

    /// The largest distance, in atomic actions, a terminal score can carry.
    /// Far beyond any search this project will run; it exists so that the
    /// bands are provably disjoint.
    pub const MAX_DISTANCE: u32 = 1_000_000;

    /// Alpha-beta's open window. Strictly outside every real score, so it can
    /// only ever be a bound, never a result; crate-private so that nothing
    /// outside the search can mistake one for a score `kind` understands.
    pub(crate) const NEG_INFINITY: Score = Score(i32::MIN);

    /// See [`Score::NEG_INFINITY`].
    pub(crate) const INFINITY: Score = Score(i32::MAX);

    /// An even position's score: what an empty table slot holds.
    pub(crate) const ZERO: Score = Score(0);

    /// The bound just under this score, for a window that has to let an equal
    /// value through as exact. Like the open bounds, it is only ever a bound.
    pub(crate) fn just_below(self) -> Score {
        Score(self.0.saturating_sub(1))
    }

    /// The root's side wins, `distance` atomic actions from the root.
    ///
    /// Panics if `distance` is `0` (the root is never a finished game: a
    /// search refuses one) or above [`Score::MAX_DISTANCE`]: either is a bug in
    /// the caller, and a score quietly outside its band would corrupt every
    /// comparison above it.
    pub fn win_in(distance: u32) -> Score {
        Score(Self::WIN_BASE - Self::checked_distance(distance))
    }

    /// The root's side loses, `distance` atomic actions from the root. The
    /// exact mirror of [`Score::win_in`]; the same panics.
    pub fn loss_in(distance: u32) -> Score {
        Score(-(Self::WIN_BASE - Self::checked_distance(distance)))
    }

    fn checked_distance(distance: u32) -> i32 {
        assert!(
            (1..=Self::MAX_DISTANCE).contains(&distance),
            "a terminal score's distance must be in 1..={}, got {distance}",
            Self::MAX_DISTANCE
        );
        distance as i32
    }

    /// This score of a position `ply` atomic actions from the root, restated as
    /// the position itself would give it: a result's distance counted from
    /// there. An evaluation is the same from anywhere.
    ///
    /// The position must not be a finished game, so that any result is still
    /// ahead of it; if it is not, this panics.
    pub(crate) fn to_node(self, ply: u32) -> Score {
        match self.kind() {
            ScoreKind::Heuristic(_) => self,
            ScoreKind::Win { in_actions } => Score::win_in(in_actions.saturating_sub(ply)),
            ScoreKind::Loss { in_actions } => Score::loss_in(in_actions.saturating_sub(ply)),
        }
    }

    /// The reverse of [`Score::to_node`]: a position's own score, read `ply`
    /// atomic actions from the root.
    pub(crate) fn to_root(self, ply: u32) -> Score {
        match self.kind() {
            ScoreKind::Heuristic(_) => self,
            ScoreKind::Win { in_actions } => Score::win_in(in_actions + ply),
            ScoreKind::Loss { in_actions } => Score::loss_in(in_actions + ply),
        }
    }

    /// Take the score apart. Panics on the open-window bounds, which are not
    /// scores and which no search returns.
    pub fn kind(self) -> ScoreKind {
        assert!(
            self != Self::NEG_INFINITY && self != Self::INFINITY,
            "an open alpha-beta bound is not a score"
        );
        let threshold = Self::WIN_BASE - Self::MAX_DISTANCE as i32;
        if self.0 >= threshold {
            ScoreKind::Win {
                in_actions: (Self::WIN_BASE - self.0) as u32,
            }
        } else if self.0 <= -threshold {
            ScoreKind::Loss {
                in_actions: (Self::WIN_BASE + self.0) as u32,
            }
        } else {
            // Only `From<Evaluation>` produces a value between the two
            // thresholds, so this cannot fail; it guards the day another
            // constructor is added.
            debug_assert!(
                self.0.abs() <= Evaluation::MAX,
                "a score between the heuristic and terminal bands"
            );
            ScoreKind::Heuristic(Evaluation(self.0))
        }
    }

    /// True for a win or a loss, false for a heuristic value.
    pub fn is_terminal(self) -> bool {
        !matches!(self.kind(), ScoreKind::Heuristic(_))
    }
}

impl From<Evaluation> for Score {
    fn from(evaluation: Evaluation) -> Score {
        Score(evaluation.0)
    }
}

impl fmt::Display for Score {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The bounds are not scores, but formatting one (in a failed assertion,
        // say) must not itself panic.
        if *self == Self::NEG_INFINITY {
            return f.write_str("-inf");
        }
        if *self == Self::INFINITY {
            return f.write_str("+inf");
        }
        match self.kind() {
            ScoreKind::Heuristic(evaluation) => write!(f, "{:+}", evaluation.get()),
            ScoreKind::Win { in_actions } => write!(f, "win in {in_actions}"),
            ScoreKind::Loss { in_actions } => write!(f, "loss in {in_actions}"),
        }
    }
}

impl fmt::Debug for Score {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Score({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_score_outranks_every_heuristic_value() {
        // The extremes of the heuristic band, including what an evaluator that
        // overflowed would saturate to, against the *weakest* terminal scores
        // (the farthest allowed distance).
        for extreme in [i64::MIN, -5_000_000, 0, 5_000_000, i64::MAX] {
            let heuristic = Score::from(Evaluation::clamped(extreme));
            assert!(
                Score::win_in(Score::MAX_DISTANCE) > heuristic,
                "{extreme} reached the win band"
            );
            assert!(
                Score::loss_in(Score::MAX_DISTANCE) < heuristic,
                "{extreme} reached the loss band"
            );
        }
    }

    #[test]
    fn a_faster_win_scores_higher_and_a_slower_loss_scores_higher() {
        for distance in 1..50 {
            assert!(Score::win_in(distance) > Score::win_in(distance + 1));
            assert!(Score::loss_in(distance) < Score::loss_in(distance + 1));
        }
    }

    #[test]
    fn a_win_and_a_loss_at_the_same_distance_are_exact_mirror_images() {
        for distance in [1, 2, 3, 17, Score::MAX_DISTANCE] {
            let win = Score::win_in(distance);
            let loss = Score::loss_in(distance);
            assert_eq!(i64::from(win.0), -i64::from(loss.0));
        }
    }

    #[test]
    fn kind_recovers_what_the_constructors_were_given() {
        assert_eq!(Score::win_in(3).kind(), ScoreKind::Win { in_actions: 3 });
        assert_eq!(Score::loss_in(1).kind(), ScoreKind::Loss { in_actions: 1 });
        assert_eq!(
            Score::win_in(Score::MAX_DISTANCE).kind(),
            ScoreKind::Win {
                in_actions: Score::MAX_DISTANCE
            }
        );
        assert_eq!(
            Score::from(Evaluation::clamped(-42)).kind(),
            ScoreKind::Heuristic(Evaluation::clamped(-42))
        );
        assert!(Score::win_in(1).is_terminal());
        assert!(Score::loss_in(9).is_terminal());
        assert!(!Score::from(Evaluation::ZERO).is_terminal());
        // The band edges themselves: the largest heuristic values are still
        // heuristic, never mistaken for a result.
        assert!(!Score::from(Evaluation::clamped(i64::MAX)).is_terminal());
        assert!(!Score::from(Evaluation::clamped(i64::MIN)).is_terminal());
    }

    #[test]
    fn an_evaluation_saturates_rather_than_overflowing_or_leaving_its_band() {
        assert_eq!(Evaluation::clamped(7).get(), 7);
        assert_eq!(Evaluation::clamped(-7).get(), -7);
        assert_eq!(Evaluation::clamped(i64::MAX).get(), Evaluation::MAX);
        assert_eq!(Evaluation::clamped(i64::MIN).get(), -Evaluation::MAX);
        assert_eq!(
            Evaluation::clamped(i64::from(Evaluation::MAX) + 1).get(),
            Evaluation::MAX
        );
        // Order inside the band is untouched.
        assert!(Evaluation::clamped(10) < Evaluation::clamped(11));
    }

    #[test]
    #[should_panic(expected = "distance must be in")]
    fn a_win_at_distance_zero_is_refused() {
        let _ = Score::win_in(0);
    }

    #[test]
    #[should_panic(expected = "distance must be in")]
    fn a_loss_beyond_the_largest_distance_is_refused() {
        let _ = Score::loss_in(Score::MAX_DISTANCE + 1);
    }

    #[test]
    #[should_panic(expected = "not a score")]
    fn the_open_window_bounds_are_not_scores() {
        let _ = Score::INFINITY.kind();
    }

    #[test]
    fn the_open_window_lies_outside_every_score() {
        for score in [
            Score::win_in(1),
            Score::loss_in(1),
            Score::from(Evaluation::clamped(i64::MAX)),
        ] {
            assert!(Score::NEG_INFINITY < score && score < Score::INFINITY);
        }
    }

    #[test]
    fn a_result_is_restated_from_a_position_and_read_back_from_any_distance() {
        // A win 9 actions from the root, seen by a position 5 actions along,
        // is 4 actions from it, and 7 from a root 3 actions before it.
        for (here, there) in [
            (Score::win_in(9), Score::win_in(4)),
            (Score::loss_in(9), Score::loss_in(4)),
        ] {
            assert_eq!(here.to_node(5), there);
            assert_eq!(there.to_root(5), here);
            assert_eq!(here.to_node(5).to_root(5), here);
        }
        assert_eq!(Score::win_in(9).to_node(5).to_root(3), Score::win_in(7));
        assert_eq!(Score::loss_in(9).to_node(5).to_root(3), Score::loss_in(7));
        let evaluation = Score::from(Evaluation::clamped(-30));
        assert_eq!(evaluation.to_node(5), evaluation);
        assert_eq!(evaluation.to_root(5), evaluation);
    }

    #[test]
    #[should_panic(expected = "distance must be in")]
    fn a_result_no_further_off_than_the_position_is_refused() {
        let _ = Score::win_in(3).to_node(3);
    }

    #[test]
    fn formatting_says_what_the_score_means() {
        assert_eq!(Score::win_in(2).to_string(), "win in 2");
        assert_eq!(Score::loss_in(4).to_string(), "loss in 4");
        assert_eq!(Score::from(Evaluation::clamped(15)).to_string(), "+15");
        assert_eq!(Score::from(Evaluation::clamped(-15)).to_string(), "-15");
        assert_eq!(Score::NEG_INFINITY.to_string(), "-inf");
        assert_eq!(format!("{:?}", Score::win_in(1)), "Score(win in 1)");
    }
}
