//! Evaluation: what a position is worth when nobody has won it yet.
//!
//! An [`Evaluator`] is a pure function from a position and a perspective to an
//! [`Evaluation`] (plan Section 12). It knows nothing about the search that
//! calls it -- not alpha-beta, not depth, not the root -- which is what lets
//! the evaluator be replaced (tuned, rewritten, learned) without touching the
//! search, and the search be changed without touching the evaluator.
//!
//! [`BasicEvaluator`] is the first one, and deliberately small: material by
//! role, plus how far each side's goal piece is from its goal. Its weights are
//! unvalidated placeholders chosen to be sensible, not measured to be strong;
//! tuning is Gate 5 work, and nothing here should be read as a claim about
//! how well it plays.

use amalgam_engine::{Coord, PieceKind, Rules, SearchPosition, Side};

use crate::score::Evaluation;

/// A heuristic judgement of a position.
///
/// # Contract
///
/// An implementation must be:
///
/// * **Pure and read-only.** The value depends on the position, the
///   perspective and the evaluator's own fixed configuration, and on nothing
///   else: no randomness, no clock, no state carried from one call to the
///   next. The search's own determinism rests on this. Taking the position by
///   shared reference makes "read-only" a compile-time fact.
/// * **Antisymmetric.** `evaluate(p, s)` is exactly the negation of
///   `evaluate(p, s.opposite())`. The game is zero-sum, and the search compares
///   values computed for the root's side only, so an evaluator that disagreed
///   with itself about whose position it was judging would be incoherent
///   without ever failing a test of one perspective alone. [`Evaluation`]'s
///   band is symmetric, so exact negation is always representable.
/// * **Independent of enumeration order.** [`SearchPosition::pieces`] is
///   unordered (it follows a hash map), so anything order-sensitive -- a float
///   sum, a "first piece found" -- would make two identical positions evaluate
///   differently from run to run.
/// * **Role-based, not kind-based.** It asks `Rules` what a kind is for (gem,
///   wildcard, goal piece, exempt from elimination) and never matches on a
///   `PieceKind` variant, exactly as the engine does not outside `Rules`.
///
/// It is called only for `Phase::Playing` positions: a finished game has a
/// result, not a value, and the search scores it from the engine's own result.
pub trait Evaluator {
    /// How good `position` is for `perspective`: positive is good for it.
    fn evaluate(&self, position: &SearchPosition<'_>, perspective: Side) -> Evaluation;
}

/// What a kind of piece is for, as far as value goes. Derived from `Rules`,
/// never from the kind itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// An ordinary piece: in the standard rules, exactly the gems.
    Standard,
    /// The kind that stands in for either half of any ability pair: one piece
    /// that is leverage for every ability at once, so it is weighed on its own
    /// rather than folded into a generic piece value.
    Wildcard,
    /// The kind that wins by reaching its goal coordinate. Its distance from
    /// that goal is a second feature, beyond its worth as a piece.
    GoalPiece,
    /// A kind that does not count toward elimination: losing every other piece
    /// loses the game however many of these remain.
    Exempt,
}

impl Role {
    const ALL: [Role; 4] = [
        Role::Standard,
        Role::Wildcard,
        Role::GoalPiece,
        Role::Exempt,
    ];

    /// The role of `kind` under `rules`. A kind can hold several of the rules'
    /// roles at once in a variant ruleset; the order of the checks below is the
    /// precedence, most specific first. A kind with none is an ordinary piece.
    fn of(rules: &Rules, kind: PieceKind) -> Role {
        if kind == rules.pieces.goal_kind {
            Role::GoalPiece
        } else if kind == rules.pieces.wildcard_kind {
            Role::Wildcard
        } else if rules
            .win
            .elimination_exempt_kinds
            .iter()
            .any(|&exempt| exempt == kind)
        {
            // Found by looking through the set, which holds a kind or so,
            // rather than by hashing `kind`: this is asked of nearly every
            // piece at every leaf (plan Section 22).
            Role::Exempt
        } else {
            Role::Standard
        }
    }

    fn index(self) -> usize {
        match self {
            Role::Standard => 0,
            Role::Wildcard => 1,
            Role::GoalPiece => 2,
            Role::Exempt => 3,
        }
    }
}

fn side_index(side: Side) -> usize {
    match side {
        Side::Square => 0,
        Side::Circle => 1,
    }
}

/// Chebyshev distance: the number of single steps (diagonals included) between
/// two coordinates on an empty plane. A lower bound on the moves a piece needs,
/// which is what a goal-progress feature wants. `i64` so no coordinate can
/// overflow it.
fn chebyshev(a: Coord, b: Coord) -> i64 {
    let dx = (i64::from(a.x) - i64::from(b.x)).abs();
    let dy = (i64::from(a.y) - i64::from(b.y)).abs();
    dx.max(dy)
}

/// The numbers [`BasicEvaluator`] turns features into value with.
///
/// Every field is a placeholder, chosen for sensible relative sizes (a goal
/// piece is worth more than a wildcard, which is worth more than a gem, which
/// is worth more than a piece that does not count toward elimination; a step
/// of goal progress is worth a fraction of a gem) and **not tuned or
/// validated against play**. Changing one is a Gate 5 activity with paired
/// strength measurements, not a tidy-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weights {
    /// Each ordinary piece (in the standard rules, each gem).
    pub standard_piece: i32,
    /// Each wildcard piece (in the standard rules, the Amalgam).
    pub wildcard_piece: i32,
    /// Each goal piece (in the standard rules, the Void), as a piece. Its
    /// progress toward the goal is `goal_progress_per_step`, separately.
    pub goal_piece: i32,
    /// Each piece that does not count toward elimination (in the standard
    /// rules, a Portal).
    pub exempt_piece: i32,
    /// Each step of closeness a side's nearest goal piece has to its goal.
    pub goal_progress_per_step: i32,
    /// The distance, in steps, at and beyond which a goal piece counts as no
    /// closer to its goal than having none. Also what a side with no goal piece
    /// is treated as. Large enough that every square of the standard board is
    /// inside it, so progress has a gradient everywhere on it
    /// (`the_default_goal_range_reaches_every_square_of_the_standard_board`).
    pub goal_range: i32,
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            standard_piece: 100,
            wildcard_piece: 150,
            goal_piece: 200,
            exempt_piece: 30,
            goal_progress_per_step: 20,
            goal_range: 24,
        }
    }
}

/// The value of a position, feature by feature, from one perspective: what
/// each feature contributes, already weighted, as the perspective's side minus
/// the opponent's. It exists so that a surprising evaluation can be explained
/// ("where did that +200 come from?") without a debugger, and so tests can
/// assert on a feature instead of on a sum.
///
/// Sums are `i64`: a weighted feature cannot overflow before [`total`]
/// saturates it.
///
/// [`total`]: Breakdown::total
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Breakdown {
    /// Ordinary pieces, by `Weights::standard_piece`.
    pub standard_material: i64,
    /// Wildcard pieces, by `Weights::wildcard_piece`.
    pub wildcard_material: i64,
    /// Goal pieces as pieces, by `Weights::goal_piece`.
    pub goal_piece_material: i64,
    /// Exempt pieces, by `Weights::exempt_piece`.
    pub exempt_material: i64,
    /// How much closer the perspective's nearest goal piece is to its goal than
    /// the opponent's is to theirs, by `Weights::goal_progress_per_step`.
    pub goal_progress: i64,
}

impl Breakdown {
    /// The features summed and saturated into an [`Evaluation`].
    pub fn total(&self) -> Evaluation {
        Evaluation::clamped(
            self.standard_material
                + self.wildcard_material
                + self.goal_piece_material
                + self.exempt_material
                + self.goal_progress,
        )
    }
}

/// Material by role, plus goal progress. Read-only, allocation-free and
/// independent of the order pieces are visited in, because everything it does
/// to them is an integer sum or a minimum.
///
/// `Default` uses [`Weights::default`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BasicEvaluator {
    weights: Weights,
}

impl BasicEvaluator {
    pub fn new(weights: Weights) -> Self {
        BasicEvaluator { weights }
    }

    pub fn weights(&self) -> &Weights {
        &self.weights
    }

    /// The features behind [`Evaluator::evaluate`] for `perspective`; `evaluate`
    /// is this breakdown's [`total`](Breakdown::total).
    pub fn breakdown(&self, position: &SearchPosition<'_>, perspective: Side) -> Breakdown {
        let rules = position.rules();
        let weights = &self.weights;

        // `[side][role]` piece counts, and each side's best closeness to its
        // goal. Both are folded in one pass over an unordered iterator, with
        // only sums and maxima, so the result cannot depend on the order.
        let mut counts = [[0i64; Role::ALL.len()]; 2];
        let mut closeness = [0i64; 2];
        let goal_of = [
            rules.goal_coord(Side::Square),
            rules.goal_coord(Side::Circle),
        ];

        for (coord, piece) in position.pieces() {
            let side = side_index(piece.side);
            let role = Role::of(rules, piece.kind);
            counts[side][role.index()] += 1;
            if role == Role::GoalPiece {
                if let Some(goal) = goal_of[side] {
                    let progress = (i64::from(weights.goal_range) - chebyshev(coord, goal)).max(0);
                    closeness[side] = closeness[side].max(progress);
                }
            }
        }

        let own = side_index(perspective);
        let opponent = 1 - own;
        let lead = |role: Role| counts[own][role.index()] - counts[opponent][role.index()];

        Breakdown {
            standard_material: lead(Role::Standard) * i64::from(weights.standard_piece),
            wildcard_material: lead(Role::Wildcard) * i64::from(weights.wildcard_piece),
            goal_piece_material: lead(Role::GoalPiece) * i64::from(weights.goal_piece),
            exempt_material: lead(Role::Exempt) * i64::from(weights.exempt_piece),
            goal_progress: (closeness[own] - closeness[opponent])
                * i64::from(weights.goal_progress_per_step),
        }
    }
}

impl Evaluator for BasicEvaluator {
    fn evaluate(&self, position: &SearchPosition<'_>, perspective: Side) -> Evaluation {
        self.breakdown(position, perspective).total()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_engine::board::{GOLDEN_COORDS, STANDARD_COORDS};
    use amalgam_engine::{Board, GameState, Piece};

    type Placement = (i32, i32, PieceKind, Side);

    fn position<'r>(
        rules: &'r Rules,
        board: &'r Board,
        placements: &[Placement],
        to_move: Side,
    ) -> SearchPosition<'r> {
        let state = GameState::from_position(
            board,
            placements
                .iter()
                .map(|&(x, y, kind, side)| (Coord::new(x, y), Piece::new(kind, side))),
            to_move,
        )
        .expect("test placements are on the board");
        SearchPosition::new(&state, rules, board).expect("a playing position")
    }

    use PieceKind::*;
    use Side::*;

    #[test]
    fn roles_follow_the_rules_for_every_kind_under_the_standard_rules() {
        let rules = Rules::standard();
        for (kind, expected) in [
            (Ruby, Role::Standard),
            (Pearl, Role::Standard),
            (Amber, Role::Standard),
            (Jade, Role::Standard),
            (Amalgam, Role::Wildcard),
            (Void, Role::GoalPiece),
            (Portal, Role::Exempt),
        ] {
            assert_eq!(Role::of(&rules, kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn roles_come_from_the_rules_not_from_the_kind() {
        // Same kinds, different rules: if the evaluator matched on a kind it
        // would not notice. Here the Ruby becomes the wildcard, the Pearl the
        // goal piece, and the Portal stops being exempt -- one rule changed for
        // each role that is found through `Rules`.
        let mut rules = Rules::standard();
        rules.pieces.wildcard_kind = Ruby;
        rules.pieces.goal_kind = Pearl;
        rules.win.elimination_exempt_kinds.clear();
        assert_eq!(Role::of(&rules, Ruby), Role::Wildcard);
        assert_eq!(Role::of(&rules, Amalgam), Role::Standard);
        assert_eq!(Role::of(&rules, Portal), Role::Standard);
        assert_eq!(Role::of(&rules, Pearl), Role::GoalPiece);
        assert_eq!(Role::of(&rules, Void), Role::Standard);
    }

    /// The roles reach the features, not only `Role::of`: one position, judged
    /// under two rule sets that differ only in which kind is the goal piece. A
    /// Square Pearl one step from Square's goal is a gem under the standard rules
    /// and a goal piece, with its progress, under the variant.
    #[test]
    fn the_features_follow_the_roles_the_rules_give() {
        let board = Board::standard();
        let standard = Rules::standard();
        let mut variant = Rules::standard();
        variant.pieces.goal_kind = Pearl;
        let evaluator = BasicEvaluator::default();
        let w = *evaluator.weights();
        let placements = [(0, 5, Pearl, Square)];

        let as_a_gem =
            evaluator.breakdown(&position(&standard, &board, &placements, Square), Square);
        assert_eq!(
            as_a_gem,
            Breakdown {
                standard_material: i64::from(w.standard_piece),
                ..Breakdown::default()
            }
        );

        let as_the_goal_piece =
            evaluator.breakdown(&position(&variant, &board, &placements, Square), Square);
        assert_eq!(
            as_the_goal_piece,
            Breakdown {
                goal_piece_material: i64::from(w.goal_piece),
                // One step from (0,6): the range less one step, per step.
                goal_progress: i64::from(w.goal_range - 1) * i64::from(w.goal_progress_per_step),
                ..Breakdown::default()
            }
        );
    }

    #[test]
    fn an_empty_board_is_even() {
        let rules = Rules::standard();
        let board = Board::standard();
        let p = position(&rules, &board, &[], Square);
        let evaluator = BasicEvaluator::default();
        assert_eq!(evaluator.breakdown(&p, Square), Breakdown::default());
        assert_eq!(evaluator.evaluate(&p, Square), Evaluation::ZERO);
    }

    #[test]
    fn one_more_gem_is_worth_exactly_its_weight() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        let level = position(
            &rules,
            &board,
            &[(0, 0, Ruby, Square), (3, 0, Pearl, Circle)],
            Square,
        );
        let ahead = position(&rules, &board, &[(0, 0, Ruby, Square)], Square);

        let level = evaluator.breakdown(&level, Square);
        let ahead = evaluator.breakdown(&ahead, Square);
        assert_eq!(level.standard_material, 0);
        assert_eq!(
            ahead.standard_material - level.standard_material,
            i64::from(evaluator.weights().standard_piece)
        );
        // Nothing else moved.
        assert_eq!(ahead.wildcard_material, 0);
        assert_eq!(ahead.goal_piece_material, 0);
        assert_eq!(ahead.exempt_material, 0);
        assert_eq!(ahead.goal_progress, 0);
    }

    #[test]
    fn the_roles_are_weighed_separately() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        let w = *evaluator.weights();
        // One piece of each role for Square, nothing for Circle. (The Amalgam
        // is off its start square, which a position built directly may do.)
        let p = position(
            &rules,
            &board,
            &[
                (0, 0, Ruby, Square),
                (1, 0, Amalgam, Square),
                (2, 0, Portal, Square),
                (-3, 0, Void, Square),
            ],
            Square,
        );
        let b = evaluator.breakdown(&p, Square);
        assert_eq!(b.standard_material, i64::from(w.standard_piece));
        assert_eq!(b.wildcard_material, i64::from(w.wildcard_piece));
        assert_eq!(b.exempt_material, i64::from(w.exempt_piece));
        assert_eq!(b.goal_piece_material, i64::from(w.goal_piece));
        assert_ne!(w.standard_piece, w.wildcard_piece);
        assert_ne!(w.standard_piece, w.exempt_piece);
        assert_ne!(w.wildcard_piece, w.goal_piece);
    }

    #[test]
    fn each_step_toward_the_goal_is_worth_the_same_amount_and_only_for_the_goal_piece() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        let step = i64::from(evaluator.weights().goal_progress_per_step);
        // Square's goal is where Circle's Amalgam starts: (0, 6).
        assert_eq!(rules.goal_coord(Square), Some(Coord::new(0, 6)));

        let progress_with_void_at = |y: i32| {
            let p = position(&rules, &board, &[(0, y, Void, Square)], Square);
            evaluator.breakdown(&p, Square).goal_progress
        };
        // Moving straight toward it (Chebyshev distance 6, 5, 4, ...).
        assert_eq!(progress_with_void_at(0) + step, progress_with_void_at(1));
        assert_eq!(progress_with_void_at(1) + step, progress_with_void_at(2));
        assert_eq!(progress_with_void_at(5) + step, progress_with_void_at(6));
        // A diagonal step that does not reduce the Chebyshev distance is not
        // progress: (0,0) and (1,0) are both 6 from (0,6).
        let sideways = position(&rules, &board, &[(1, 0, Void, Square)], Square);
        assert_eq!(
            evaluator.breakdown(&sideways, Square).goal_progress,
            progress_with_void_at(0)
        );

        // A gem standing on the goal square is not a goal piece: no progress.
        let gem = position(&rules, &board, &[(0, 6, Ruby, Square)], Square);
        assert_eq!(evaluator.breakdown(&gem, Square).goal_progress, 0);
        // And the nearest of two goal pieces is the one that counts.
        let two = position(
            &rules,
            &board,
            &[(0, 0, Void, Square), (0, 4, Void, Square)],
            Square,
        );
        assert_eq!(
            evaluator.breakdown(&two, Square).goal_progress,
            progress_with_void_at(4)
        );
    }

    #[test]
    fn a_goal_piece_beyond_the_range_is_no_closer_than_having_none() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::new(Weights {
            goal_range: 3,
            ..Weights::default()
        });
        // Distance 6 from (0, 6) is outside a range of 3.
        let far = position(&rules, &board, &[(0, 0, Void, Square)], Square);
        let none = position(&rules, &board, &[], Square);
        assert_eq!(evaluator.breakdown(&far, Square).goal_progress, 0);
        assert_eq!(evaluator.breakdown(&none, Square).goal_progress, 0);
        // Inside it, there is progress.
        let near = position(&rules, &board, &[(0, 4, Void, Square)], Square);
        assert!(evaluator.breakdown(&near, Square).goal_progress > 0);
    }

    #[test]
    fn each_side_is_measured_against_its_own_goal() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        // Circle's goal is Square's Amalgam square, (0, -6). A Circle Void at
        // (0, -3) is 3 away; Square's Void at (0, 0) is 6 from (0, 6).
        let p = position(
            &rules,
            &board,
            &[(0, 0, Void, Square), (0, -3, Void, Circle)],
            Square,
        );
        let b = evaluator.breakdown(&p, Square);
        let step = i64::from(evaluator.weights().goal_progress_per_step);
        // Circle is 3 steps closer to its goal than Square is to its own.
        assert_eq!(b.goal_progress, -3 * step);
        assert_eq!(b.goal_piece_material, 0);
    }

    #[test]
    fn every_feature_is_antisymmetric_in_the_perspective() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        let p = position(
            &rules,
            &board,
            &[
                (0, 0, Ruby, Square),
                (2, 0, Pearl, Square),
                (4, 0, Jade, Circle),
                (-3, 3, Void, Square),
                (3, -3, Void, Circle),
                (0, 6, Amalgam, Circle),
                (6, 6, Portal, Circle),
                (-6, 6, Portal, Circle),
            ],
            Circle,
        );
        let a = evaluator.breakdown(&p, Square);
        let b = evaluator.breakdown(&p, Circle);
        assert_eq!(
            Breakdown {
                standard_material: -b.standard_material,
                wildcard_material: -b.wildcard_material,
                goal_piece_material: -b.goal_piece_material,
                exempt_material: -b.exempt_material,
                goal_progress: -b.goal_progress,
            },
            a
        );
        assert_eq!(
            evaluator.evaluate(&p, Square).get(),
            -evaluator.evaluate(&p, Circle).get()
        );
        // The perspective is not the side to move: both are asked of one
        // position, and the side to move changes nothing.
        let other_to_move = position(
            &rules,
            &board,
            &[
                (0, 0, Ruby, Square),
                (2, 0, Pearl, Square),
                (4, 0, Jade, Circle),
                (-3, 3, Void, Square),
                (3, -3, Void, Circle),
                (0, 6, Amalgam, Circle),
                (6, 6, Portal, Circle),
                (-6, 6, Portal, Circle),
            ],
            Square,
        );
        assert_eq!(
            evaluator.evaluate(&other_to_move, Square),
            evaluator.evaluate(&p, Square)
        );
    }

    #[test]
    fn extreme_weights_saturate_without_breaking_antisymmetry_or_the_band() {
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::new(Weights {
            standard_piece: i32::MAX,
            wildcard_piece: i32::MAX,
            goal_piece: i32::MAX,
            exempt_piece: i32::MAX,
            goal_progress_per_step: i32::MAX,
            goal_range: i32::MAX,
        });
        let p = position(
            &rules,
            &board,
            &[
                (0, 0, Ruby, Square),
                (1, 0, Ruby, Square),
                (2, 0, Ruby, Square),
                (0, 6, Amalgam, Circle),
            ],
            Square,
        );
        let for_square = evaluator.evaluate(&p, Square);
        let for_circle = evaluator.evaluate(&p, Circle);
        assert_eq!(for_square.get(), Evaluation::MAX);
        assert_eq!(for_circle.get(), -Evaluation::MAX);
    }

    #[test]
    fn the_default_goal_range_reaches_every_square_of_the_standard_board() {
        let rules = Rules::standard();
        let range = i64::from(Weights::default().goal_range);
        for side in [Square, Circle] {
            let goal = rules
                .goal_coord(side)
                .expect("the standard rules have goals");
            let farthest = STANDARD_COORDS
                .iter()
                .chain(GOLDEN_COORDS.iter())
                .map(|&(x, y)| chebyshev(Coord::new(x, y), goal))
                .max()
                .expect("the board has coordinates");
            assert!(
                farthest < range,
                "a square {farthest} steps from {side:?}'s goal is outside the range {range}"
            );
        }
    }

    #[test]
    fn the_result_does_not_depend_on_the_order_pieces_were_inserted_in() {
        // `SearchPosition::pieces` iterates a `HashMap`, whose order differs from
        // one instance to the next, so building the same position many times
        // exercises many iteration orders.
        let rules = Rules::standard();
        let board = Board::standard();
        let evaluator = BasicEvaluator::default();
        let mut placements: Vec<Placement> = vec![
            (0, 0, Ruby, Square),
            (1, 1, Pearl, Square),
            (2, 0, Amber, Circle),
            (-3, 3, Void, Square),
            (3, -3, Void, Circle),
            (0, 6, Amalgam, Circle),
            (0, -6, Amalgam, Square),
            (6, 6, Portal, Circle),
            (-6, -6, Portal, Square),
            (4, 4, Jade, Circle),
            (5, 0, Ruby, Circle),
        ];
        let reference = evaluator.breakdown(&position(&rules, &board, &placements, Square), Square);
        for rotation in 0..placements.len() {
            placements.rotate_left(1);
            let p = position(&rules, &board, &placements, Square);
            assert_eq!(
                evaluator.breakdown(&p, Square),
                reference,
                "rotation {rotation}"
            );
        }
        placements.reverse();
        let p = position(&rules, &board, &placements, Square);
        assert_eq!(evaluator.breakdown(&p, Square), reference);
    }
}
