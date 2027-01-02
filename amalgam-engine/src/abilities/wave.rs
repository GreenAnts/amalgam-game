use crate::abilities::{
    direction_between, is_amplified, is_eliminable_enemy, moved_piece_of_kind_at, relevant_after,
    SidePieces,
};
use crate::board::Board;
use crate::coord::Coord;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, Side};
use crate::rules::{AreaAbilityRules, Rules};
use crate::state::GameState;
use std::ops::ControlFlow;

/// One available wave: firing `pair` in `direction` eliminates every
/// piece listed in `targets` at once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WaveOption {
    pub pair: (Coord, Coord),
    pub direction: (i32, i32),
    pub amplified: bool,
    pub targets: Vec<Coord>,
}

impl WaveOption {
    /// The member of `pair` the wave fires from: the fan spreads outward from
    /// it, in `direction`. Derived rather than stored, so the option stays
    /// as small and as cheap to compare as search needs it to be; meaningful
    /// only for an option `wave_options` produced. Crate-private: nothing
    /// outside the engine needs a wave's firing end, and what a client draws
    /// comes from `area`.
    pub(crate) fn origin(&self) -> Coord {
        let (a, b) = self.pair;
        if direction_between(a, b) == self.direction {
            b
        } else {
            a
        }
    }

    /// Every on-board coordinate this wave sweeps, whether or not anything
    /// stands there: the whole fan, not only the enemies in it. In the
    /// order the fan is walked, which is also the order `targets` lists the
    /// eliminated pieces in, each coordinate once.
    ///
    /// `targets` is exactly the eliminable enemies among these coordinates --
    /// both come from one traversal (`for_each_area_coord`), so what a client
    /// draws as the wave's reach cannot drift from what the wave eliminates.
    /// Computed on demand from the option and the rules; it is deliberately
    /// not stored on `WaveOption`, which `legal_actions` builds for every
    /// pair at every node of a search.
    pub fn area(&self, rules: &Rules, board: &Board) -> Vec<Coord> {
        let mut covered = Vec::new();
        for_each_area_coord(
            self.origin(),
            self.direction,
            self.amplified,
            &rules.abilities.wave,
            |coord| {
                if board.is_on_board(coord) {
                    covered.push(coord);
                }
            },
        );
        covered
    }
}

/// Every wave available to `side` right now, given what (if
/// anything) moved this turn. Same relevance pattern as fire -- see
/// `fire::fire_options`.
pub fn wave_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: Option<Coord>,
) -> Vec<WaveOption> {
    let mine = SidePieces::of(state, side);
    wave_options_after(state, rules, board, &mine, moved.as_slice())
}

/// [`wave_options`] for all of `moved` at once -- a wave is offered, once, if
/// any of them makes it relevant -- reading pieces already listed.
pub(crate) fn wave_options_after(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
    moved: &[Coord],
) -> Vec<WaveOption> {
    let cfg = &rules.abilities.wave;
    let mut options = Vec::new();
    let _ = try_for_each_shot(state, cfg, mine, moved, |shot| {
        let targets = area_targets(state, board, mine.side(), &shot, cfg);
        if !targets.is_empty() {
            options.push(WaveOption {
                pair: shot.pair,
                direction: shot.direction,
                amplified: shot.amplified,
                targets,
            });
        }
        ControlFlow::Continue(())
    });
    options
}

/// Whether [`wave_options_after`] would list anything, without building a
/// target list.
pub(crate) fn has_wave_option(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    mine: &SidePieces,
    moved: &[Coord],
) -> bool {
    let cfg = &rules.abilities.wave;
    try_for_each_shot(state, cfg, mine, moved, |shot| {
        let mut hit = false;
        for_each_target(state, board, mine.side(), &shot, cfg, |_| hit = true);
        if hit {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .is_break()
}

/// One end of a relevant pair, ready to fire. It is an option only if its fan
/// holds something to eliminate.
struct Shot {
    pair: (Coord, Coord),
    fire_from: Coord,
    direction: (i32, i32),
    amplified: bool,
}

/// Calls `visit` with both ends of every relevant pair, until it breaks.
fn try_for_each_shot(
    state: &GameState,
    cfg: &AreaAbilityRules,
    mine: &SidePieces,
    moved: &[Coord],
    mut visit: impl FnMut(Shot) -> ControlFlow<()>,
) -> ControlFlow<()> {
    mine.try_for_each_pair(&cfg.eligible_kinds, Coord::is_adjacent, |a, b| {
        let dir = direction_between(a, b);
        let reverse = (-dir.0, -dir.1);
        let amp_forward = b.step(dir);
        let amp_backward = a.step(reverse);

        let relevant = relevant_after(moved, |m| {
            m == a
                || m == b
                || moved_piece_of_kind_at(state, m, cfg.amplifier_kind, amp_forward)
                || moved_piece_of_kind_at(state, m, cfg.amplifier_kind, amp_backward)
        });
        if !relevant {
            return ControlFlow::Continue(());
        }

        for (fire_from, direction) in [(b, dir), (a, reverse)] {
            let amplified = is_amplified(
                state,
                mine.side(),
                fire_from.step(direction),
                cfg.amplifier_kind,
                cfg.amplifier_must_be_friendly,
            );
            visit(Shot {
                pair: (a, b),
                fire_from,
                direction,
                amplified,
            })?;
        }
        ControlFlow::Continue(())
    })
}

/// The eliminable enemies in the fan `for_each_area_coord` walks from
/// `origin` in direction `dir` -- this *is* the elimination list, not a
/// bounding shape, and it comes out in the order the fan is walked.
fn area_targets(
    state: &GameState,
    board: &Board,
    side: Side,
    shot: &Shot,
    cfg: &AreaAbilityRules,
) -> Vec<Coord> {
    let mut targets = Vec::new();
    for_each_target(state, board, side, shot, cfg, |coord| targets.push(coord));
    targets
}

/// Calls `visit` with each enemy `shot` would eliminate, in the order its fan
/// is walked.
fn for_each_target(
    state: &GameState,
    board: &Board,
    side: Side,
    shot: &Shot,
    cfg: &AreaAbilityRules,
    mut visit: impl FnMut(Coord),
) {
    for_each_area_coord(
        shot.fire_from,
        shot.direction,
        shot.amplified,
        cfg,
        |coord| {
            if is_eliminable_enemy(
                state,
                board,
                side,
                coord,
                shot.amplified,
                &cfg.immune_unless_amplified,
            ) {
                visit(coord);
            }
        },
    );
}

/// Calls `visit` with every coordinate of the fan extending outward from
/// `origin` in direction `dir`, in a fixed order -- the one place the fan's
/// shape is defined: `forward_dist` rows deep, `sideways_dist` coordinates
/// either side of the centerline, plus (only for a diagonal direction) an
/// extra interleaved half-row between each pair of rows, to cover the
/// diagonal grid spacing.
///
/// The order is part of the notation contract: `area_targets` lists its
/// eliminations in it, and a notation record's elimination list is compared
/// in order. Coordinates are *not* filtered to the board here, since the
/// walk needs no board; the callers that need only on-board squares filter.
///
/// Every coordinate is visited exactly once, so no caller needs a "seen"
/// set: rows sit at whole steps along `dir` and `right`, half-rows at half
/// steps, and `dir` and `right` are perpendicular, so no two coincide.
/// `a_wave_never_visits_a_coordinate_twice` pins that.
fn for_each_area_coord(
    origin: Coord,
    dir: (i32, i32),
    amplified: bool,
    cfg: &AreaAbilityRules,
    mut visit: impl FnMut(Coord),
) {
    let is_diagonal = dir.0 != 0 && dir.1 != 0;
    let right = (-dir.1, dir.0); // perpendicular to dir

    let forward_dist: i32 = if amplified {
        cfg.forward_amplified as i32
    } else {
        cfg.forward_normal as i32
    };
    let sideways_dist: i32 = if amplified {
        cfg.sideways_amplified as i32
    } else {
        cfg.sideways_normal as i32
    };

    for i in 1..=forward_dist {
        let leftmost_x = origin.x + i * dir.0 - sideways_dist * right.0;
        let leftmost_y = origin.y + i * dir.1 - sideways_dist * right.1;

        for j in 0..=(sideways_dist * 2) {
            visit(Coord::new(
                leftmost_x + j * right.0,
                leftmost_y + j * right.1,
            ));
        }

        // Diagonal directions step a longer geometric distance per unit
        // than orthogonal ones, so an extra half-offset row is needed
        // between each pair of forward rows to keep the fan continuous.
        if is_diagonal && i < forward_dist {
            let sub_leftmost_x = leftmost_x + (dir.0 + right.0) / 2;
            let sub_leftmost_y = leftmost_y + (dir.1 + right.1) / 2;

            for k in 0..(sideways_dist * 2) {
                visit(Coord::new(
                    sub_leftmost_x + k * right.0,
                    sub_leftmost_y + k * right.1,
                ));
            }
        }
    }
}

/// Apply a wave: remove every piece in `option.targets`, each removal
/// reported to `rec`.
pub(crate) fn apply_wave<R: MutationRecorder>(
    state: &mut GameState,
    option: &WaveOption,
    rec: &mut R,
) -> Vec<(Coord, Piece)> {
    let mut eliminated = Vec::new();
    for &coord in &option.targets {
        if let Some(piece) = state.remove_piece(rec, coord) {
            eliminated.push((coord, piece));
        }
    }
    eliminated
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Board, STANDARD_COORDS};
    use crate::coord::DIRECTIONS;
    use crate::mutation::NoRecorder;
    use crate::piece::{Piece, PieceKind};
    use crate::rules::Rules;
    use crate::test_support::{random_position, Rng};
    use std::collections::{BTreeSet, HashSet};

    fn empty_state() -> GameState {
        GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid")
    }

    fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
        state.editor_set_piece(coord, Piece::new(kind, side));
    }

    /// Moved from the (now integration-only) `tests/ability_wave.rs`:
    /// exercises `apply_wave`, which became `pub(crate)` closing C-01.
    #[test]
    fn wave_eliminates_every_enemy_in_the_area_at_once() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(3, 1), PieceKind::Ruby, Side::Circle); // in the eastward fan
        place(
            &mut state,
            Coord::new(4, -2),
            PieceKind::Amber,
            Side::Circle,
        ); // in the eastward fan

        let options = wave_options(&state, &rules, &board, Side::Square, None);
        let forward = options
            .iter()
            .find(|o| o.direction == (1, 0))
            .expect("eastward wave should exist");

        assert!(forward.targets.contains(&Coord::new(3, 1)));
        assert!(forward.targets.contains(&Coord::new(4, -2)));

        let eliminated = apply_wave(&mut state, forward, &mut NoRecorder);
        assert_eq!(eliminated.len(), 2);
        assert!(state.piece_at(Coord::new(3, 1)).is_none());
        assert!(state.piece_at(Coord::new(4, -2)).is_none());
    }

    // ---- The area a wave sweeps ------------------------------------------

    /// The raw fan from `origin`, exactly as `for_each_area_coord` walks it
    /// (not filtered to the board, in walking order).
    fn fan(origin: Coord, dir: (i32, i32), amplified: bool) -> Vec<Coord> {
        let rules = Rules::standard();
        let mut walked = Vec::new();
        for_each_area_coord(origin, dir, amplified, &rules.abilities.wave, |coord| {
            walked.push(coord)
        });
        walked
    }

    /// Two Square pearls side by side at (0,0)/(1,0), an enemy inside the
    /// eastward fan so that wave is on offer, and -- when `void` -- a Square
    /// Void on the amplifier square straight ahead of the pair.
    fn eastward_wave(void: bool) -> (Rules, Board, WaveOption) {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(4, 1), PieceKind::Ruby, Side::Circle);
        if void {
            place(&mut state, Coord::new(2, 0), PieceKind::Void, Side::Square);
        }
        let option = wave_options(&state, &rules, &board, Side::Square, None)
            .into_iter()
            .find(|o| o.direction == (1, 0))
            .expect("the eastward wave is on offer");
        assert_eq!(option.amplified, void);
        (rules, board, option)
    }

    /// Regression test for PREQ-03 (GUI spec `20_PREREQUISITES`): the engine
    /// used to compute the fan and keep only the enemies in it, so a client
    /// had nothing authoritative to draw the wave's area from.
    #[test]
    fn the_area_is_the_whole_fan_not_only_the_enemies_in_it() {
        let (rules, board, option) = eastward_wave(false);
        // Four rows deep, two squares either side of the centreline, walked
        // row by row from the low-y side: the order `targets` is listed in.
        let mut expected = Vec::new();
        for x in 2..=5 {
            for y in -2..=2 {
                expected.push(Coord::new(x, y));
            }
        }
        assert!(
            expected.iter().all(|&c| board.is_on_board(c)),
            "this test leans on the whole fan being on the board"
        );
        assert_eq!(option.area(&rules, &board), expected);
        assert_eq!(option.targets, vec![Coord::new(4, 1)]);
    }

    #[test]
    fn an_amplified_wave_covers_the_wider_fan_including_its_own_amplifier() {
        let (rules, board, option) = eastward_wave(true);
        let mut expected = Vec::new();
        for x in 2..=6 {
            for y in -3..=3 {
                expected.push(Coord::new(x, y));
            }
        }
        assert!(
            expected.iter().all(|&c| board.is_on_board(c)),
            "this test leans on the whole fan being on the board"
        );
        let area = option.area(&rules, &board);
        assert_eq!(area, expected);
        // The Void's own square is part of the area even though nothing
        // standing there is ever a target.
        assert!(area.contains(&Coord::new(2, 0)));
    }

    #[test]
    fn a_diagonal_fan_interleaves_a_half_row_between_its_rows() {
        let walked = fan(Coord::new(0, 0), (1, 1), false);
        // Row one, then the half-row between rows one and two, then row two...
        assert_eq!(
            walked[..9],
            [
                Coord::new(3, -1),
                Coord::new(2, 0),
                Coord::new(1, 1),
                Coord::new(0, 2),
                Coord::new(-1, 3),
                Coord::new(3, 0),
                Coord::new(2, 1),
                Coord::new(1, 2),
                Coord::new(0, 3),
            ]
        );
        // ...and as a whole: every point two to eight steps up the diagonal
        // (x + y in 2..=8) and within four of its centreline (three on the
        // odd, half-row diagonals).
        let mut expected = BTreeSet::new();
        for x in -10i32..=10 {
            for y in -10i32..=10 {
                let (along, across) = (x + y, (x - y).abs());
                let reach = if along % 2 == 0 { 4 } else { 3 };
                if (2..=8).contains(&along) && across <= reach {
                    expected.insert(Coord::new(x, y));
                }
            }
        }
        assert_eq!(walked.iter().copied().collect::<BTreeSet<_>>(), expected);
    }

    /// Rows lie at whole steps along `dir` and `right`, half-rows at half
    /// steps, so nothing is walked twice and no "seen" set is needed. The
    /// counts pin the fan's size too: rows of `2 * sideways + 1`, plus -- on
    /// a diagonal -- a half-row of `2 * sideways` between each pair of rows.
    #[test]
    fn a_wave_never_visits_a_coordinate_twice() {
        let rules = Rules::standard();
        let cfg = &rules.abilities.wave;
        for amplified in [false, true] {
            let (forward, sideways) = if amplified {
                (cfg.forward_amplified, cfg.sideways_amplified)
            } else {
                (cfg.forward_normal, cfg.sideways_normal)
            };
            let (forward, sideways) = (forward as usize, sideways as usize);
            for dir in DIRECTIONS {
                let walked = fan(Coord::new(0, 0), dir, amplified);
                let distinct: HashSet<Coord> = walked.iter().copied().collect();
                assert_eq!(
                    distinct.len(),
                    walked.len(),
                    "{dir:?} (amplified: {amplified}) walks a coordinate twice"
                );
                let rows = forward * (2 * sideways + 1);
                let half_rows = if dir.0 != 0 && dir.1 != 0 {
                    forward.saturating_sub(1) * 2 * sideways
                } else {
                    0
                };
                assert_eq!(
                    walked.len(),
                    rows + half_rows,
                    "{dir:?} (amplified: {amplified}) sweeps the wrong number of squares"
                );
            }
        }
    }

    fn rotated_quarter_turn(c: Coord) -> Coord {
        Coord::new(-c.y, c.x)
    }

    /// `c` reflected in the line through the origin along `axis` (one of the
    /// eight unit directions, so the divisions are exact).
    fn reflected_in(c: Coord, axis: (i32, i32)) -> Coord {
        let along = c.x * axis.0 + c.y * axis.1;
        let length_squared = axis.0 * axis.0 + axis.1 * axis.1;
        Coord::new(
            2 * along * axis.0 / length_squared - c.x,
            2 * along * axis.1 / length_squared - c.y,
        )
    }

    /// Independent of how the fan is built: a wave is the same shape whichever
    /// way it faces, and symmetric about its own centreline -- so a half-row
    /// or a row placed wrongly for one direction fails here even if it is
    /// placed consistently wrong.
    #[test]
    fn every_direction_sweeps_the_same_fan_turned_to_face_it() {
        let origin = Coord::new(0, 0);
        for amplified in [false, true] {
            for i in 0..DIRECTIONS.len() {
                let (from, to) = (DIRECTIONS[i], DIRECTIONS[(i + 2) % DIRECTIONS.len()]);
                assert_eq!(
                    rotated_quarter_turn(Coord::new(from.0, from.1)),
                    Coord::new(to.0, to.1),
                    "this test leans on DIRECTIONS running in 45-degree steps"
                );
                let turned: BTreeSet<Coord> = fan(origin, from, amplified)
                    .into_iter()
                    .map(rotated_quarter_turn)
                    .collect();
                let faced: BTreeSet<Coord> = fan(origin, to, amplified).into_iter().collect();
                assert_eq!(turned, faced, "{from:?} turned a quarter is not {to:?}");
            }
            for dir in DIRECTIONS {
                let swept: BTreeSet<Coord> = fan(origin, dir, amplified).into_iter().collect();
                let mirrored: BTreeSet<Coord> =
                    swept.iter().map(|&c| reflected_in(c, dir)).collect();
                assert_eq!(
                    swept, mirrored,
                    "{dir:?} is not symmetric about its centreline"
                );
            }
        }
    }

    #[test]
    fn the_origin_is_the_pair_member_the_wave_fires_from() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(1, 0), PieceKind::Pearl, Side::Square);
        place(&mut state, Coord::new(4, 1), PieceKind::Ruby, Side::Circle); // east of the pair
        place(&mut state, Coord::new(-3, 1), PieceKind::Ruby, Side::Circle); // west of it

        let options = wave_options(&state, &rules, &board, Side::Square, None);
        let origin_facing = |dir| {
            options
                .iter()
                .find(|o| o.direction == dir)
                .expect("a wave in that direction is on offer")
                .origin()
        };
        assert_eq!(origin_facing((1, 0)), Coord::new(1, 0));
        assert_eq!(origin_facing((-1, 0)), Coord::new(0, 0));
    }

    #[test]
    fn the_area_stops_at_the_edge_of_the_board() {
        let rules = Rules::standard();
        let board = Board::standard();
        // The first east-firing pair, in board-constant order, whose fan the
        // board's edge cuts off.
        let (origin, on_board) = STANDARD_COORDS
            .iter()
            .map(|&(x, y)| Coord::new(x, y))
            .filter(|&origin| board.is_on_board(origin.offset(-1, 0)))
            .find_map(|origin| {
                let full: Vec<Coord> = (1..=4)
                    .flat_map(|ahead| (-2..=2).map(move |aside| origin.offset(ahead, aside)))
                    .collect();
                let on_board: Vec<Coord> = full
                    .iter()
                    .copied()
                    .filter(|&c| board.is_on_board(c))
                    .collect();
                (!on_board.is_empty() && on_board.len() < full.len()).then_some((origin, on_board))
            })
            .expect("some east-firing fan is cut off by the edge of the board");

        // Built by hand: the geometry needs no pieces, and no target is
        // required to ask for it.
        let option = WaveOption {
            pair: (origin.offset(-1, 0), origin),
            direction: (1, 0),
            amplified: false,
            targets: Vec::new(),
        };
        assert_eq!(option.area(&rules, &board), on_board);
    }

    /// Over dense random positions, for every wave on offer: `targets` is
    /// exactly the eliminable enemies among the area's coordinates, in the
    /// area's order, and the area is a sane fan -- distinct on-board squares,
    /// all strictly ahead of the piece it fires from. The oracle restates the
    /// elimination rule from the ruleset rather than calling the engine's
    /// own predicate.
    #[test]
    fn a_waves_targets_are_exactly_the_eliminable_enemies_in_its_area() {
        let rules = Rules::standard();
        let board = Board::standard();
        let cfg = &rules.abilities.wave;
        let mut rng = Rng::new(0x57A7_E0F5);

        let (mut checked, mut amplified, mut diagonal, mut orthogonal, mut immune_spared) =
            (0, 0, 0, 0, 0);
        for _ in 0..6_000 {
            let state = random_position(&mut rng, &board);
            for side in [Side::Square, Side::Circle] {
                for option in wave_options(&state, &rules, &board, side, None) {
                    let area = option.area(&rules, &board);
                    let context = format!("{option:?} for {side:?}");

                    let distinct: HashSet<Coord> = area.iter().copied().collect();
                    assert_eq!(
                        distinct.len(),
                        area.len(),
                        "{context}: a square listed twice"
                    );
                    assert!(
                        area.iter().all(|&c| board.is_on_board(c)),
                        "{context}: an off-board square in the area"
                    );

                    let origin = option.origin();
                    assert!(
                        option.pair.0 == origin || option.pair.1 == origin,
                        "{context}: fires from a piece outside its pair"
                    );
                    for &c in &area {
                        let ahead = (c.x - origin.x) * option.direction.0
                            + (c.y - origin.y) * option.direction.1;
                        assert!(ahead > 0, "{context}: {c} is not ahead of {origin}");
                    }

                    let eliminable = |c: Coord| {
                        state.piece_at(c).is_some_and(|p| {
                            p.side != side
                                && (option.amplified
                                    || !cfg.immune_unless_amplified.contains(&p.kind))
                        })
                    };
                    let expected: Vec<Coord> =
                        area.iter().copied().filter(|&c| eliminable(c)).collect();
                    assert_eq!(option.targets, expected, "{context}");

                    checked += 1;
                    amplified += usize::from(option.amplified);
                    if option.direction.0 != 0 && option.direction.1 != 0 {
                        diagonal += 1;
                    } else {
                        orthogonal += 1;
                    }
                    if area.iter().any(|&c| {
                        state.piece_at(c).is_some_and(|p| {
                            p.side != side && cfg.immune_unless_amplified.contains(&p.kind)
                        }) && !option.targets.contains(&c)
                    }) {
                        immune_spared += 1;
                    }
                }
            }
        }

        // The corpus must actually reach each case, or this passes vacuously.
        for (what, count) in [
            ("waves", checked),
            ("amplified waves", amplified),
            ("diagonal waves", diagonal),
            ("orthogonal waves", orthogonal),
            (
                "waves sparing an immune piece inside their area",
                immune_spared,
            ),
        ] {
            assert!(count >= 10, "the corpus reached only {count} {what}");
        }
    }
}
