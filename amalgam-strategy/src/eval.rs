//! Tactics under the plan. amalgam-ai's alpha-beta decides the moves; the
//! plans chosen at the start of the turn decide what its leaves are worth.
//! Captures, losses and wins come from looking ahead, not from hand-written
//! checks, and the opponent's plan counts against us, so the search can see
//! when getting in the way is worth a turn.

use amalgam_ai::{Evaluation, Evaluator};
use amalgam_engine::{Coord, Piece, PieceKind, SearchPosition, Side};

use crate::knowledge::value;
use crate::planner::{distance, nexus_reach, straggle, Grid};

/// One square a plan wants filled.
pub struct Goal {
    pub kinds: &'static [PieceKind],
    pub spot: Coord,
    pub weight: f32,
    /// Moves with its group rather than holding a fixed post.
    pub travels: bool,
}

pub struct PlanEval {
    pub me: Side,
    /// One list per plan, heaviest goals first.
    pub mine: Vec<Vec<Goal>>,
    /// What the opponent seems to be building.
    pub theirs: Vec<Vec<Goal>>,
}

/// A square still to cover is worth this much.
const PER_SQUARE: f32 = 12.0;
/// How much the opponent's progress counts against my own.
const BLOCKING: f32 = 0.6;

impl PlanEval {
    fn progress(
        &self,
        position: &SearchPosition<'_>,
        pieces: &[(Coord, Piece)],
        grid: &Grid,
        side: Side,
    ) -> f32 {
        let board = position.board();
        let plans = if side == self.me {
            &self.mine
        } else {
            &self.theirs
        };
        let mut used = 0u64;
        let mut total = 0.0;
        for plan in plans {
            let mut group: Vec<Coord> = Vec::with_capacity(plan.len());
            let mut far = 0.0;
            for goal in plan {
                let nearest = pieces
                    .iter()
                    .enumerate()
                    .filter(|(i, (_, p))| {
                        used & (1 << i) == 0 && p.side == side && goal.kinds.contains(&p.kind)
                    })
                    .map(|(i, &(at, p))| (distance(board, p.kind, at, goal.spot), i, at))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((mut d, i, at)) = nearest else {
                    total -= PER_SQUARE * goal.weight * 14.0;
                    continue;
                };
                used |= 1 << i;
                if d > 0.0 && grid.get(goal.spot).is_some() {
                    d += 3.0;
                }
                far += d;
                total -= PER_SQUARE * goal.weight * d;
                if goal.travels {
                    group.push(at);
                    if d > 0.0 {
                        total +=
                            5.0 * goal.weight * nexus_reach(grid, board, at, goal.spot).min(4.0);
                    }
                }
            }
            if far > 0.0 {
                total -= 7.0 * straggle(&group);
            }
        }
        total
    }
}

impl Evaluator for PlanEval {
    fn evaluate(&self, position: &SearchPosition<'_>, perspective: Side) -> Evaluation {
        // Sorted, so that equal positions score equally however they arose.
        let mut pieces: Vec<(Coord, Piece)> = position.pieces().collect();
        pieces.sort_unstable_by_key(|(at, _)| *at);
        let grid = Grid::new(&pieces);
        let material: f32 = pieces
            .iter()
            .map(|(_, p)| {
                if p.side == self.me {
                    value(p.kind)
                } else {
                    -value(p.kind)
                }
            })
            .sum();
        let score = material + self.progress(position, &pieces, &grid, self.me)
            - BLOCKING * self.progress(position, &pieces, &grid, self.me.opposite());
        let sign = if perspective == self.me { 1.0 } else { -1.0 };
        Evaluation::clamped((sign * score) as i64)
    }
}
