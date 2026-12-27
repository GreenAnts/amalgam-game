//! Wave and Sap as *areas* (ABL-11..16, ABL-24..26).
//!
//! The client lists these abilities one intent per eliminated enemy, because
//! any of those pieces is an equally valid way to name the same action. The
//! player does not choose a piece, though: the area is the target, drawn as one
//! box and clicked anywhere inside it. So the GUI folds the per-target intents
//! back into one [`AreaOption`] per engine option, using nothing but what the
//! client reports: each intent's `ability_area` (the engine's own geometry)
//! and the pair the intent already carries. No reach, fan or segment is worked
//! out here; the box is only the smallest rectangle around the squares the
//! engine named.
//!
//! This is built once per state change, with the options (see
//! `LiveSession::refresh`), never per frame.

use super::command::Ability;
use amalgam_client::{AbilityArea, ActionIntent, ActionKind, ActionOption, EngineError};
use amalgam_engine::Coord;

/// A Wave's or a Sap's box: the smallest rectangle, turned to the area's own
/// axis, that holds every square the engine says the ability covers, each
/// taken as the full cell around its intersection.
///
/// It lives on the board's integer grid, not on the screen, and in whole
/// numbers, so what it encloses is exact and a test can say so. Two
/// projections of a grid position are enough: `p` along the axis and `q`
/// across it, `p = ax*x + ay*y` and `q = ax*y - ay*x` for an axis `(ax, ay)`.
/// For a row or column that is just `x` and `y`; for a diagonal it is `x + y`
/// and `y - x`, which step by two between neighbouring squares on the
/// diagonal and by one between squares of the same diagonal band.
///
/// The edges are stored in half-units of `p` and `q`, with the half-cell
/// margin already added: half a cell is `1/2` unit on a row or column and `1`
/// unit on a diagonal (half a cell, seen along a diagonal), so `2p` and `2q`
/// compare against whole numbers either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaBox {
    axis: (i32, i32),
    /// Lowest and highest `2p` inside the box, margin included.
    along: (i32, i32),
    /// Lowest and highest `2q` inside the box, margin included.
    across: (i32, i32),
}

impl AreaBox {
    /// The box around `covered`, turned to `axis`, or `None` if nothing is
    /// covered. `axis` is one of the four board lines, as [`axis_of`] gives.
    pub fn around(covered: &[Coord], axis: (i32, i32)) -> Option<Self> {
        let margin = axis.0.abs() + axis.1.abs();
        let mut cells = covered.iter().map(|c| project(axis, c.x, c.y));
        let (p, q) = cells.next()?;
        let (mut p_lo, mut p_hi, mut q_lo, mut q_hi) = (p, p, q, q);
        for (p, q) in cells {
            p_lo = p_lo.min(p);
            p_hi = p_hi.max(p);
            q_lo = q_lo.min(q);
            q_hi = q_hi.max(q);
        }
        Some(Self {
            axis,
            along: (2 * p_lo - margin, 2 * p_hi + margin),
            across: (2 * q_lo - margin, 2 * q_hi + margin),
        })
    }

    /// The four corners in grid space, in drawing order.
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (p0, p1) = (self.along.0 as f32 / 2.0, self.along.1 as f32 / 2.0);
        let (q0, q1) = (self.across.0 as f32 / 2.0, self.across.1 as f32 / 2.0);
        [(p0, q0), (p1, q0), (p1, q1), (p0, q1)].map(|(p, q)| self.grid_at(p, q))
    }

    /// The middle of the box in grid space: the focus overlapping areas are
    /// measured from (ABL-26).
    pub fn center(&self) -> (f32, f32) {
        self.grid_at(
            (self.along.0 + self.along.1) as f32 / 4.0,
            (self.across.0 + self.across.1) as f32 / 4.0,
        )
    }

    /// Whether a grid position, anywhere between intersections included, is
    /// inside the box. The edge counts: the box is its own hitbox (ABL-16).
    pub fn contains(&self, (gx, gy): (f32, f32)) -> bool {
        let (p, q) = (
            self.axis.0 as f32 * gx + self.axis.1 as f32 * gy,
            self.axis.0 as f32 * gy - self.axis.1 as f32 * gx,
        );
        let (p, q) = (2.0 * p, 2.0 * q);
        (self.along.0 as f32..=self.along.1 as f32).contains(&p)
            && (self.across.0 as f32..=self.across.1 as f32).contains(&q)
    }

    /// The grid position of a point given by its `p` and `q`.
    fn grid_at(&self, p: f32, q: f32) -> (f32, f32) {
        let (ax, ay) = (self.axis.0 as f32, self.axis.1 as f32);
        let norm = ax * ax + ay * ay;
        ((p * ax - q * ay) / norm, (p * ay + q * ax) / norm)
    }

    /// Whether the centre of the intersection at `coord` is strictly inside
    /// the box, not on its edge.
    #[cfg(test)]
    fn strictly_encloses(&self, coord: Coord) -> bool {
        let (p, q) = project(self.axis, coord.x, coord.y);
        self.along.0 < 2 * p
            && 2 * p < self.along.1
            && self.across.0 < 2 * q
            && 2 * q < self.across.1
    }

    #[cfg(test)]
    fn encloses(&self, coord: Coord) -> bool {
        let (p, q) = project(self.axis, coord.x, coord.y);
        self.along.0 <= 2 * p
            && 2 * p <= self.along.1
            && self.across.0 <= 2 * q
            && 2 * q <= self.across.1
    }
}

fn project(axis: (i32, i32), x: i32, y: i32) -> (i32, i32) {
    (axis.0 * x + axis.1 * y, axis.0 * y - axis.1 * x)
}

/// The board line a pair of pieces lie on, named by the one of its two steps
/// that points rightward (or upward, on a column): `(1, 0)`, `(0, 1)`, `(1, 1)`
/// or `(1, -1)`.
///
/// A Wave fans out along the line through its pair and a Sap runs along it, so
/// this is the way the area's box is turned. A pair that is not on a line at
/// all (the engine never offers one) falls back to a row rather than panicking.
pub fn axis_of(first: Coord, second: Coord) -> (i32, i32) {
    let (dx, dy) = (second.x - first.x, second.y - first.y);
    let on_a_line = (dx != 0 || dy != 0) && (dx == 0 || dy == 0 || dx.abs() == dy.abs());
    let (sx, sy) = if on_a_line {
        (dx.signum(), dy.signum())
    } else {
        (1, 0)
    };
    if sx < 0 || (sx == 0 && sy < 0) {
        (-sx, -sy)
    } else {
        (sx, sy)
    }
}

/// One Wave or Sap the player could fire, as a region of the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaOption {
    pub ability: Ability,
    /// What committing this area sends: the first intent, in the engine's
    /// canonical order, that names it. Every intent that names the same
    /// engine option resolves to it, so which one is sent does not matter.
    pub intent: ActionIntent,
    /// The pair of pieces that fire it.
    pub sources: (Coord, Coord),
    /// Every square the engine says it sweeps, empty ones included.
    pub covered: Vec<Coord>,
    /// The enemies it eliminates: the targets of the intents that name it.
    pub targets: Vec<Coord>,
    /// The box that is drawn, and clicked.
    pub bbox: AreaBox,
}

/// The pair, amplification and target an area intent names; `None` for any
/// other kind of intent.
fn area_parts(intent: ActionIntent) -> Option<(Ability, (Coord, Coord), Coord)> {
    match intent {
        ActionIntent::Wave {
            first,
            second,
            target,
            ..
        } => Some((Ability::Wave, (first, second), target)),
        ActionIntent::Sap {
            first,
            second,
            target,
            ..
        } => Some((Ability::Sap, (first, second), target)),
        _ => None,
    }
}

/// Folds the Wave and Sap options into areas, in the options' own order.
///
/// `area_of` is the client's `ability_area`; it is a parameter so this stays
/// pure and testable. Two intents are the same area when they name the same
/// ability, the same pair and the same covered squares: the two directions of
/// one pair share a pair but not an area, and two pairs that happened to sweep
/// the same squares stay two options, because they are fired by different
/// pieces.
///
/// Amplification never splits an area in two. It is a fact of the position (an
/// amplifier piece stands on a particular square), not something the player
/// picks, so overlap only ever arises between different pairs or directions.
///
/// An error from `area_of` is returned rather than skipped: an area that
/// silently vanished would read as "this ability covers nothing".
pub fn group_areas(
    options: &[ActionOption],
    mut area_of: impl FnMut(ActionIntent) -> Result<AbilityArea, EngineError>,
) -> Result<Vec<AreaOption>, EngineError> {
    let mut areas: Vec<AreaOption> = Vec::new();
    for option in options {
        if !matches!(option.kind, ActionKind::Wave | ActionKind::Sap) {
            continue;
        }
        let Some((ability, sources, target)) = area_parts(option.action) else {
            continue;
        };
        let area = area_of(option.action)?;
        match areas
            .iter_mut()
            .find(|a| a.ability == ability && a.sources == sources && a.covered == area.covered)
        {
            Some(existing) => {
                if !existing.targets.contains(&target) {
                    existing.targets.push(target);
                }
            }
            None => {
                // An area with nothing in it cannot be drawn or aimed at, and
                // the client promises there is never one; if that promise
                // broke, say so rather than lose the area quietly.
                let bbox = AreaBox::around(&area.covered, axis_of(sources.0, sources.1))
                    .ok_or_else(|| EngineError::Backend {
                        message: "ability_area returned an area with no squares".to_owned(),
                    })?;
                areas.push(AreaOption {
                    ability,
                    intent: option.action,
                    sources,
                    covered: area.covered,
                    targets: vec![target],
                    bbox,
                });
            }
        }
    }
    Ok(areas)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: fn(i32, i32) -> Coord = Coord::new;

    fn wave(pair: ((i32, i32), (i32, i32)), target: (i32, i32)) -> ActionOption {
        let target = C(target.0, target.1);
        ActionOption {
            action: ActionIntent::Wave {
                first: C((pair.0).0, (pair.0).1),
                second: C((pair.1).0, (pair.1).1),
                target,
                amplified: false,
            },
            kind: ActionKind::Wave,
            target: Some(target),
        }
    }

    fn sap(pair: ((i32, i32), (i32, i32)), target: (i32, i32)) -> ActionOption {
        let mut option = wave(pair, target);
        if let ActionIntent::Wave {
            first,
            second,
            target,
            amplified,
        } = option.action
        {
            option.action = ActionIntent::Sap {
                first,
                second,
                target,
                amplified,
            };
            option.kind = ActionKind::Sap;
        }
        option
    }

    /// A stand-in for the client: the area is a function of the target only,
    /// the way a real option's area is a function of the option.
    fn area_by_target(intent: ActionIntent) -> Result<AbilityArea, EngineError> {
        let (_, _, target) = area_parts(intent).expect("an area intent");
        let row = if target.y >= 0 { 1 } else { -1 };
        Ok(AbilityArea {
            covered: (0..4).map(|x| C(x, row)).collect(),
        })
    }

    #[test]
    fn abl_11_14_every_intent_naming_one_option_folds_into_one_area() {
        let options = [
            wave(((0, 0), (1, 0)), (2, 1)),
            wave(((0, 0), (1, 0)), (3, 1)),
        ];
        let areas = group_areas(&options, area_by_target).unwrap();
        assert_eq!(areas.len(), 1);
        assert_eq!(areas[0].targets, vec![C(2, 1), C(3, 1)]);
        assert_eq!(
            areas[0].covered,
            (0..4).map(|x| C(x, 1)).collect::<Vec<_>>()
        );
        assert_eq!(areas[0].sources, (C(0, 0), C(1, 0)));
        assert_eq!(areas[0].intent, options[0].action, "the first names it");
    }

    #[test]
    fn the_two_directions_of_one_pair_are_two_areas() {
        let options = [
            wave(((0, 0), (1, 0)), (2, 1)),
            wave(((0, 0), (1, 0)), (2, -1)),
        ];
        let areas = group_areas(&options, area_by_target).unwrap();
        assert_eq!(areas.len(), 2);
        assert_ne!(areas[0].covered, areas[1].covered);
    }

    #[test]
    fn two_pairs_over_the_same_squares_stay_two_options() {
        let options = [
            wave(((0, 0), (1, 0)), (2, 1)),
            wave(((5, 5), (6, 5)), (2, 1)),
        ];
        let areas = group_areas(&options, area_by_target).unwrap();
        assert_eq!(areas.len(), 2, "different pieces fire them");
        assert_eq!(areas[0].covered, areas[1].covered);
    }

    #[test]
    fn waves_and_saps_are_never_mixed_and_other_kinds_are_ignored() {
        let mv = ActionOption {
            action: ActionIntent::Move {
                from: C(0, 0),
                to: C(0, 1),
            },
            kind: ActionKind::Move,
            target: Some(C(0, 1)),
        };
        let options = [
            mv,
            wave(((0, 0), (1, 0)), (2, 1)),
            sap(((0, 0), (1, 0)), (2, 1)),
        ];
        let areas = group_areas(&options, area_by_target).unwrap();
        let kinds: Vec<_> = areas.iter().map(|a| a.ability).collect();
        assert_eq!(kinds, vec![Ability::Wave, Ability::Sap]);
    }

    #[test]
    fn a_client_that_cannot_give_an_area_is_an_error_not_an_empty_list() {
        let options = [wave(((0, 0), (1, 0)), (2, 1))];
        let result = group_areas(&options, |_| {
            Err(EngineError::Backend {
                message: "no areas".to_owned(),
            })
        });
        assert!(result.is_err());
    }

    // ---- the box, exactly ----------------------------------------------------

    #[test]
    fn a_row_fan_gets_a_box_half_a_cell_past_its_squares() {
        // The `wave` scenario's fan: x = 2..=5, y = -2..=2.
        let covered: Vec<Coord> = (2..=5)
            .flat_map(|x| (-2..=2).map(move |y| C(x, y)))
            .collect();
        let b = AreaBox::around(&covered, (1, 0)).unwrap();
        assert_eq!(b.along, (3, 11));
        assert_eq!(b.across, (-5, 5));
        assert_eq!(
            b.corners(),
            [(1.5, -2.5), (5.5, -2.5), (5.5, 2.5), (1.5, 2.5)]
        );
        assert_eq!(b.center(), (3.5, 0.0));
        assert!(
            b.contains((1.5, 0.0)) && b.contains((5.5, 2.5)),
            "the edge counts"
        );
        assert!(!b.contains((1.49, 0.0)) && !b.contains((3.0, 2.51)));
    }

    #[test]
    fn a_column_sap_gets_a_box_turned_to_its_column() {
        let covered = [C(10, 1), C(10, 2), C(10, 3)];
        let b = AreaBox::around(&covered, (0, 1)).unwrap();
        // Which corner comes first is a matter of winding; the rectangle is
        // one cell wide and three tall, half a cell past its squares.
        let xs = b.corners().map(|c| c.0);
        let ys = b.corners().map(|c| c.1);
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), 9.5);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), 10.5);
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), 0.5);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), 3.5);
        assert_eq!(b.center(), (10.0, 2.0));
    }

    #[test]
    fn a_diagonal_box_is_a_turned_rectangle_that_stops_midway_to_the_next_square() {
        let covered = [C(3, 3), C(4, 4), C(5, 5)];
        let b = AreaBox::around(&covered, (1, 1)).unwrap();
        // Corners of a rectangle turned 45 degrees: its long side runs from
        // between (2, 2) and (3, 3) to between (5, 5) and (6, 6).
        assert_eq!(
            b.corners(),
            [(3.0, 2.0), (6.0, 5.0), (5.0, 6.0), (2.0, 3.0)]
        );
        assert_eq!(b.center(), (4.0, 4.0));
        assert!(b.contains((4.0, 4.0)) && b.contains((4.4, 3.7)));
        assert!(!b.contains((2.0, 2.0)), "the square before it is outside");
        assert!(!b.contains((6.0, 6.0)), "and so is the one after");
    }

    #[test]
    fn a_pair_names_its_line_whichever_way_round_and_the_axis_is_canonical() {
        for (a, b, axis) in [
            ((0, 0), (1, 0), (1, 0)),
            ((1, 0), (0, 0), (1, 0)),
            ((0, 0), (0, 3), (0, 1)),
            ((0, 3), (0, 0), (0, 1)),
            ((0, 0), (2, 2), (1, 1)),
            ((2, 2), (0, 0), (1, 1)),
            ((0, 0), (2, -2), (1, -1)),
            ((2, -2), (0, 0), (1, -1)),
            ((0, 0), (-3, 3), (1, -1)),
        ] {
            assert_eq!(axis_of(C(a.0, a.1), C(b.0, b.1)), axis, "{a:?} {b:?}");
        }
        // Not a line at all: a row, not a panic.
        assert_eq!(axis_of(C(0, 0), C(2, 1)), (1, 0));
        assert_eq!(axis_of(C(4, 4), C(4, 4)), (1, 0));
    }

    #[test]
    fn an_area_with_no_squares_is_an_error_not_a_vanished_area() {
        let options = [wave(((0, 0), (1, 0)), (2, 1))];
        let result = group_areas(&options, |_| {
            Ok(AbilityArea {
                covered: Vec::new(),
            })
        });
        assert!(result.is_err());
    }

    // ---- the box against the engine's own areas -------------------------------
    //
    // These run the engine's own `area` over every Wave and Sap the standard
    // board can produce, so a change to a fan or a segment that the box could
    // no longer follow fails the build instead of drawing a wrong box.

    use amalgam_engine::abilities::sap::SapOption;
    use amalgam_engine::abilities::wave::WaveOption;
    use amalgam_engine::board::{GOLDEN_COORDS, STANDARD_COORDS};
    use amalgam_engine::coord::DIRECTIONS;
    use amalgam_engine::{Board, Rules};
    use std::collections::HashSet;

    /// Every intersection of the standard board, from the engine's own lists.
    fn board_cells() -> Vec<Coord> {
        GOLDEN_COORDS
            .iter()
            .chain(STANDARD_COORDS.iter())
            .map(|&(x, y)| C(x, y))
            .collect()
    }

    /// The box is the area: every square the engine covers is inside it, and
    /// no other square of the board lies strictly inside it, so pointing into
    /// the box never means a square the engine did not name.
    fn assert_box_is_the_area(covered: &[Coord], axis: (i32, i32), cells: &[Coord], what: &str) {
        let covered_set: HashSet<Coord> = covered.iter().copied().collect();
        let b = AreaBox::around(covered, axis).unwrap_or_else(|| panic!("{what}: no squares"));
        for &c in covered {
            assert!(b.encloses(c), "{what}: covered {c:?} is outside its box");
        }
        for &c in cells {
            assert!(
                covered_set.contains(&c) || !b.strictly_encloses(c),
                "{what}: {c:?} is inside the box but the engine does not cover it"
            );
        }
    }

    #[test]
    fn every_wave_the_board_can_fire_has_a_box_that_is_exactly_its_area() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let cells = board_cells();
        let mut checked = 0;
        for &origin in &cells {
            for dir in DIRECTIONS {
                // A wave fans out from one end of its pair, along the line
                // through the pair: the pair is the origin and the square
                // behind it.
                let behind = origin.step((-dir.0, -dir.1));
                if !board.is_on_board(behind) {
                    continue;
                }
                for amplified in [false, true] {
                    let option = WaveOption {
                        pair: (behind, origin),
                        direction: dir,
                        amplified,
                        targets: Vec::new(),
                    };
                    let covered = option.area(&rules, &board);
                    if covered.is_empty() {
                        continue;
                    }
                    let axis = axis_of(behind, origin);
                    assert_eq!(
                        axis,
                        axis_of(C(0, 0), C(dir.0, dir.1)),
                        "the wave's own line"
                    );
                    assert_box_is_the_area(
                        &covered,
                        axis,
                        &cells,
                        &format!("wave from {origin:?} towards {dir:?}, amplified {amplified}"),
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 5000, "only {checked} waves were swept");
    }

    #[test]
    fn every_sap_the_board_can_fire_has_a_box_that_is_exactly_its_area() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let cells = board_cells();
        let mut checked = 0;
        for &a in &cells {
            for dir in DIRECTIONS {
                for distance in 2..=24 {
                    let b = C(a.x + dir.0 * distance, a.y + dir.1 * distance);
                    // Each unordered pair once; both on the board.
                    if !board.is_on_board(b) || b < a {
                        continue;
                    }
                    for amplified in [false, true] {
                        let option = SapOption {
                            pair: (a, b),
                            amplified,
                            targets: Vec::new(),
                        };
                        let covered = option.area(&rules, &board);
                        if covered.is_empty() {
                            continue;
                        }
                        assert_box_is_the_area(
                            &covered,
                            axis_of(a, b),
                            &cells,
                            &format!("sap between {a:?} and {b:?}, amplified {amplified}"),
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 5000, "only {checked} saps were swept");
    }
}
