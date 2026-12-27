//! Opening plans (DEC-040/042): while setup runs, a side may follow a saved
//! opening. The next placement is applied automatically at each of that
//! side's setup turns, one per turn; cancelling stops future placements and
//! never reverts what was placed.

use crate::openings::Opening;
use amalgam_engine::{Coord, PieceKind, Side};
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    name: String,
    remaining: VecDeque<(PieceKind, Coord)>,
}

#[derive(Debug, Default)]
pub struct SetupPlans {
    square: Option<Plan>,
    circle: Option<Plan>,
}

impl SetupPlans {
    fn slot(&mut self, side: Side) -> &mut Option<Plan> {
        match side {
            Side::Square => &mut self.square,
            Side::Circle => &mut self.circle,
        }
    }

    pub fn start(&mut self, side: Side, opening: &Opening) {
        *self.slot(side) = Some(Plan {
            name: opening.name.clone(),
            remaining: opening.placements.iter().copied().collect(),
        });
    }

    pub fn clear(&mut self) {
        self.square = None;
        self.circle = None;
    }

    /// The opening `side` is following, if any.
    pub fn active(&self, side: Side) -> Option<&str> {
        let plan = match side {
            Side::Square => &self.square,
            Side::Circle => &self.circle,
        };
        plan.as_ref().map(|p| p.name.as_str())
    }

    /// Takes the next placement for `side`; a finished plan is dropped.
    pub fn next(&mut self, side: Side) -> Option<(PieceKind, Coord)> {
        let slot = self.slot(side);
        let plan = slot.as_mut()?;
        let placement = plan.remaining.pop_front();
        if plan.remaining.is_empty() {
            *slot = None;
        }
        placement
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opening() -> Opening {
        Opening {
            name: "Test".to_owned(),
            side: Side::Square,
            placements: vec![
                (PieceKind::Amber, Coord::new(2, -7)),
                (PieceKind::Pearl, Coord::new(1, -8)),
            ],
        }
    }

    #[test]
    fn placements_come_out_in_order_and_a_finished_plan_disappears() {
        let mut plans = SetupPlans::default();
        plans.start(Side::Square, &opening());
        assert_eq!(plans.active(Side::Square), Some("Test"));
        assert_eq!(
            plans.next(Side::Square),
            Some((PieceKind::Amber, Coord::new(2, -7)))
        );
        assert_eq!(
            plans.next(Side::Square),
            Some((PieceKind::Pearl, Coord::new(1, -8)))
        );
        assert_eq!(plans.active(Side::Square), None, "exhausted");
        assert_eq!(plans.next(Side::Square), None);
    }

    #[test]
    fn a_plan_belongs_to_one_side() {
        let mut plans = SetupPlans::default();
        plans.start(Side::Square, &opening());
        assert_eq!(plans.next(Side::Circle), None);
        assert_eq!(plans.active(Side::Square), Some("Test"));
        plans.clear();
        assert_eq!(plans.active(Side::Square), None);
    }
}
