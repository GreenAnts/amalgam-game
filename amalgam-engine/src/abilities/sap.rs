use crate::abilities::{eligible_pairs, is_amplified, is_eliminable_enemy, is_pair_relevant};
use crate::board::Board;
use crate::coord::Coord;
use crate::mutation::MutationRecorder;
use crate::piece::{Piece, PieceKind, Side};
use crate::rules::{Rules, SegmentAbilityRules};
use crate::state::GameState;
use std::collections::HashSet;

/// One available sap: activating `pair` eliminates every piece listed in
/// `targets` at once.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SapOption {
    pub pair: (Coord, Coord),
    pub amplified: bool,
    pub targets: Vec<Coord>,
}

impl SapOption {
    /// Every on-board coordinate this sap covers, whether or not anything
    /// stands there: the segment between the pair and, when `amplified`, the
    /// lines flanking it -- not only the enemies on them. In the order the
    /// region is walked, which is also the order `targets` lists the
    /// eliminated pieces in, each coordinate once.
    ///
    /// `targets` is exactly the eliminable enemies among these coordinates --
    /// both come from one traversal (`for_each_area_coord`), so what a client
    /// draws as the sap's reach cannot drift from what the sap eliminates.
    /// Computed on demand from the option and the rules; it is deliberately
    /// not stored on `SapOption`, which `legal_actions` builds for every
    /// aligned pair at every node of a search.
    pub fn area(&self, rules: &Rules, board: &Board) -> Vec<Coord> {
        let segment = points_between(self.pair.0, self.pair.1);
        let mut covered: Vec<Coord> = Vec::new();
        for_each_area_coord(
            self.pair,
            &segment,
            self.amplified,
            rules.abilities.sap.parallel_offset,
            |coord| {
                // The diagonal flanks interpolate overlapping points, so the
                // same square can be walked twice; keep the first, which is
                // where `targets` lists it.
                if board.is_on_board(coord) && !covered.contains(&coord) {
                    covered.push(coord);
                }
            },
        );
        covered
    }
}

/// Every sap available to `side` right now, given what (if anything)
/// moved this turn.
pub fn sap_options(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    side: Side,
    moved: Option<Coord>,
) -> Vec<SapOption> {
    let cfg = &rules.abilities.sap;
    let pairs = eligible_pairs(state, side, &cfg.eligible_kinds, Coord::is_aligned_with);

    let mut options = Vec::new();
    for (a, b) in pairs {
        let segment = points_between(a, b);

        let relevant = is_pair_relevant(moved, a, b)
            || moved_amplifier_on_segment(state, moved, cfg.amplifier_kind, &segment);
        if !relevant {
            continue;
        }

        if let Some(opt) = sap_option(state, board, side, (a, b), &segment, cfg) {
            options.push(opt);
        }
    }
    options
}

/// True if the piece that just moved this turn landed somewhere on
/// `segment` and is of `amplifier_kind`. (Whether that also amplifies is
/// decided separately by `is_amplified`, using `amplifier_must_be_friendly`
/// -- this only decides whether the ability is *offered* at all.)
fn moved_amplifier_on_segment(
    state: &GameState,
    moved: Option<Coord>,
    amplifier_kind: PieceKind,
    segment: &[Coord],
) -> bool {
    let landed_at = match moved {
        Some(m) => m,
        None => return false,
    };
    if !segment.contains(&landed_at) {
        return false;
    }
    match state.piece_at(landed_at) {
        Some(p) => p.kind == amplifier_kind,
        None => false,
    }
}

fn sap_option(
    state: &GameState,
    board: &Board,
    side: Side,
    pair: (Coord, Coord),
    segment: &[Coord],
    cfg: &SegmentAbilityRules,
) -> Option<SapOption> {
    // Amplification is determined by scanning the whole segment first,
    // independent of target collection: an enemy Void on the segment is
    // still a valid target below, it just never sets `amplified`, per
    // `amplifier_must_be_friendly`.
    let mut amplified = false;
    for &pt in segment {
        if is_amplified(
            state,
            side,
            pt,
            cfg.amplifier_kind,
            cfg.amplifier_must_be_friendly,
        ) {
            amplified = true;
            break;
        }
    }

    // A coordinate can be walked twice (see `for_each_area_coord`); it is
    // listed, and so eliminated, once.
    let mut seen: HashSet<Coord> = HashSet::new();
    let mut targets = Vec::new();
    for_each_area_coord(pair, segment, amplified, cfg.parallel_offset, |coord| {
        if is_eliminable_enemy(
            state,
            board,
            side,
            coord,
            amplified,
            &cfg.immune_unless_amplified,
        ) && seen.insert(coord)
        {
            targets.push(coord);
        }
    });

    if targets.is_empty() {
        None
    } else {
        Some(SapOption {
            pair,
            amplified,
            targets,
        })
    }
}

/// Calls `visit` with every coordinate of the region a sap between `pair`
/// sweeps, in a fixed order -- the one place that region is defined: first
/// the `segment` strictly between the pair, then, when `amplified`, the
/// lines `parallel_offset` to either side of it.
///
/// The order is part of the notation contract: `sap_option` lists its
/// eliminations in it, and a notation record's elimination list is compared
/// in order. Coordinates are not filtered to the board here (the walk needs
/// no board), and one can be visited twice -- on a diagonal, neighbouring
/// segment points interpolate the same flank square -- so every caller keeps
/// the first visit.
fn for_each_area_coord(
    pair: (Coord, Coord),
    segment: &[Coord],
    amplified: bool,
    parallel_offset: i32,
    mut visit: impl FnMut(Coord),
) {
    for &pt in segment {
        visit(pt);
    }
    if amplified {
        for pt in parallel_line_candidates(pair.0, pair.1, parallel_offset) {
            visit(pt);
        }
    }
}

/// Coordinates strictly between `a` and `b` along their shared line (`a`
/// and `b` must be aligned -- same row, column, or diagonal, at any
/// distance). Excludes both endpoints.
fn points_between(a: Coord, b: Coord) -> Vec<Coord> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let step_x = dx.signum();
    let step_y = dy.signum();
    let distance = dx.abs().max(dy.abs());

    let mut points = Vec::new();
    for i in 1..distance {
        points.push(Coord::new(a.x + i * step_x, a.y + i * step_y));
    }
    points
}

/// Coordinates `offset` to either side of the line from `a` to `b`: for
/// an orthogonal (vertical/horizontal) line, simply `offset` over from
/// every main-line point; for a diagonal line, `offset` perpendicular
/// from every main-line point, plus two extra interpolated coordinates
/// per side per point to cover the diagonal grid spacing (this
/// interpolation is only verified correct for `offset == 1`, the only
/// value the reference implementation ever uses).
fn parallel_line_candidates(a: Coord, b: Coord, offset: i32) -> Vec<Coord> {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let dir = (dx.signum(), dy.signum());
    let is_diagonal = dx != 0 && dy != 0;
    let perp = (-dir.1, dir.0);

    let mut candidates = Vec::new();
    for pt in points_between(a, b) {
        let p1 = Coord::new(pt.x + perp.0 * offset, pt.y + perp.1 * offset);
        let p2 = Coord::new(pt.x - perp.0 * offset, pt.y - perp.1 * offset);
        candidates.push(p1);
        candidates.push(p2);

        if is_diagonal {
            if (p1.x - pt.x).abs() == offset {
                candidates.push(Coord::new(p1.x, pt.y));
                candidates.push(Coord::new(pt.x, p1.y));
            }
            if (p2.x - pt.x).abs() == offset {
                candidates.push(Coord::new(p2.x, pt.y));
                candidates.push(Coord::new(pt.x, p2.y));
            }
        }
    }
    candidates
}

/// Apply a sap: remove every piece in `option.targets`, each removal
/// reported to `rec`.
pub(crate) fn apply_sap<R: MutationRecorder>(
    state: &mut GameState,
    option: &SapOption,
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
    use crate::mutation::NoRecorder;
    use crate::piece::Piece;
    use crate::rules::Rules;
    use crate::test_support::{random_position, Rng};

    fn empty_state() -> GameState {
        GameState::from_position(&Board::standard(), std::iter::empty(), Side::Square)
            .expect("an empty position is always valid")
    }

    fn place(state: &mut GameState, coord: Coord, kind: PieceKind, side: Side) {
        state.editor_set_piece(coord, Piece::new(kind, side));
    }

    /// Moved from the (now integration-only) `tests/ability_sap.rs`: this
    /// exercises `apply_sap`, which became `pub(crate)` as part of closing
    /// C-01 (public low-level mutators bypassing `turn::apply_action`), so
    /// it can no longer live in a `tests/` integration test.
    #[test]
    fn apply_sap_removes_every_target_at_once() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 2), PieceKind::Void, Side::Square);
        place(&mut state, Coord::new(0, 3), PieceKind::Ruby, Side::Circle);
        place(&mut state, Coord::new(0, 4), PieceKind::Pearl, Side::Circle);

        let options = sap_options(&state, &rules, &board, Side::Square, None);
        let option = options.first().unwrap();
        let eliminated = apply_sap(&mut state, option, &mut NoRecorder);

        assert_eq!(eliminated.len(), 2);
        assert!(state.piece_at(Coord::new(0, 3)).is_none());
        assert!(state.piece_at(Coord::new(0, 4)).is_none());
    }

    // ---- The area a sap covers -------------------------------------------

    /// The only sap on offer to Square in `state`.
    fn the_only_sap(state: &GameState, rules: &Rules, board: &Board) -> SapOption {
        let mut options = sap_options(state, rules, board, Side::Square, None);
        assert_eq!(options.len(), 1, "expected exactly one sap: {options:?}");
        options.remove(0)
    }

    /// Regression test for PREQ-03 (GUI spec `20_PREREQUISITES`): the engine
    /// used to compute the region and keep only the enemies in it, so a client
    /// had nothing authoritative to draw the sap's area from.
    #[test]
    fn an_unamplified_sap_covers_the_segment_between_its_pair() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 3), PieceKind::Ruby, Side::Circle);
        // Beside the segment, so only an amplified sap would reach it.
        place(&mut state, Coord::new(1, 4), PieceKind::Pearl, Side::Circle);

        let option = the_only_sap(&state, &rules, &board);
        assert!(!option.amplified);
        // Strictly between the pair -- neither Amber -- empty squares included.
        assert_eq!(
            option.area(&rules, &board),
            vec![Coord::new(0, 2), Coord::new(0, 3), Coord::new(0, 4)]
        );
        assert_eq!(option.targets, vec![Coord::new(0, 3)]);
    }

    #[test]
    fn an_amplified_sap_also_covers_the_lines_either_side_of_the_segment() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 1), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 5), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(0, 2), PieceKind::Void, Side::Square); // amplifies
        place(&mut state, Coord::new(0, 3), PieceKind::Ruby, Side::Circle);
        place(&mut state, Coord::new(1, 4), PieceKind::Pearl, Side::Circle); // on a flank

        let option = the_only_sap(&state, &rules, &board);
        assert!(option.amplified);
        // The segment first, then the two flanking lines point by point.
        assert_eq!(
            option.area(&rules, &board),
            vec![
                Coord::new(0, 2),
                Coord::new(0, 3),
                Coord::new(0, 4),
                Coord::new(-1, 2),
                Coord::new(1, 2),
                Coord::new(-1, 3),
                Coord::new(1, 3),
                Coord::new(-1, 4),
                Coord::new(1, 4),
            ]
        );
        // Listed in the order the area is walked: the segment, then a flank.
        assert_eq!(option.targets, vec![Coord::new(0, 3), Coord::new(1, 4)]);
    }

    /// Pins the diagonal flank interpolation as it stands. Neighbouring
    /// segment points interpolate the same two flank squares, so the walk
    /// reaches (1,2) and (2,1) twice -- once each is listed, and once each is
    /// eliminated.
    #[test]
    fn a_diagonal_sap_lists_each_flank_square_once() {
        let rules = Rules::standard();
        let board = Board::standard();
        let mut state = empty_state();
        place(&mut state, Coord::new(0, 0), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(3, 3), PieceKind::Amber, Side::Square);
        place(&mut state, Coord::new(1, 1), PieceKind::Void, Side::Square); // amplifies
        place(&mut state, Coord::new(1, 2), PieceKind::Ruby, Side::Circle); // walked twice
        place(&mut state, Coord::new(2, 1), PieceKind::Pearl, Side::Circle); // walked twice

        let option = the_only_sap(&state, &rules, &board);
        assert!(option.amplified);
        assert_eq!(
            option.area(&rules, &board),
            vec![
                // the segment
                Coord::new(1, 1),
                Coord::new(2, 2),
                // flanks of (1,1)
                Coord::new(0, 2),
                Coord::new(2, 0),
                Coord::new(0, 1),
                Coord::new(1, 2),
                Coord::new(2, 1),
                Coord::new(1, 0),
                // flanks of (2,2), minus the two already listed
                Coord::new(1, 3),
                Coord::new(3, 1),
                Coord::new(2, 3),
                Coord::new(3, 2),
            ]
        );
        assert_eq!(option.targets, vec![Coord::new(1, 2), Coord::new(2, 1)]);
    }

    #[test]
    fn the_area_stops_at_the_edge_of_the_board() {
        let rules = Rules::standard();
        let board = Board::standard();
        // The first amplifiable vertical sap, in board-constant order, with
        // a flanking line the board's edge cuts off.
        let (x, y) = STANDARD_COORDS
            .iter()
            .copied()
            .find(|&(x, y)| {
                let column_on_board = (0..=4).all(|d| board.is_on_board(Coord::new(x, y + d)));
                let flanks: Vec<bool> = (1..=3)
                    .flat_map(|d| {
                        [-1, 1].map(|side| board.is_on_board(Coord::new(x + side, y + d)))
                    })
                    .collect();
                column_on_board && flanks.contains(&true) && flanks.contains(&false)
            })
            .expect("some vertical sap has a flank the edge of the board cuts off");

        let mut state = empty_state();
        place(&mut state, Coord::new(x, y), PieceKind::Amber, Side::Square);
        place(
            &mut state,
            Coord::new(x, y + 4),
            PieceKind::Amber,
            Side::Square,
        );
        place(
            &mut state,
            Coord::new(x, y + 2),
            PieceKind::Void,
            Side::Square,
        );
        place(
            &mut state,
            Coord::new(x, y + 1),
            PieceKind::Ruby,
            Side::Circle,
        );
        let option = the_only_sap(&state, &rules, &board);
        assert!(option.amplified);

        let mut expected: Vec<Coord> = (1..=3).map(|d| Coord::new(x, y + d)).collect();
        for d in 1..=3 {
            for side in [-1, 1] {
                expected.push(Coord::new(x + side, y + d));
            }
        }
        expected.retain(|&c| board.is_on_board(c));
        assert!(expected.len() < 9, "the edge should have cut something off");
        assert_eq!(option.area(&rules, &board), expected);
    }

    /// Over dense random positions, for every sap on offer: `targets` is
    /// exactly the eliminable enemies among the area's coordinates, in the
    /// area's order, and the area lists distinct on-board squares. The oracle
    /// restates the elimination rule from the ruleset rather than calling the
    /// engine's own predicate.
    #[test]
    fn a_saps_targets_are_exactly_the_eliminable_enemies_in_its_area() {
        let rules = Rules::standard();
        let board = Board::standard();
        let cfg = &rules.abilities.sap;
        let mut rng = Rng::new(0x5A9_C0DE);

        let (mut checked, mut amplified, mut diagonal, mut orthogonal, mut flank_targets) =
            (0, 0, 0, 0, 0);
        let mut immune_spared = 0;
        for _ in 0..12_000 {
            let state = random_position(&mut rng, &board);
            for side in [Side::Square, Side::Circle] {
                for option in sap_options(&state, &rules, &board, side, None) {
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

                    let segment = points_between(option.pair.0, option.pair.1);
                    checked += 1;
                    amplified += usize::from(option.amplified);
                    if option.pair.0.x != option.pair.1.x && option.pair.0.y != option.pair.1.y {
                        diagonal += 1;
                    } else {
                        orthogonal += 1;
                    }
                    if option.targets.iter().any(|t| !segment.contains(t)) {
                        flank_targets += 1;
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
            ("saps", checked),
            ("amplified saps", amplified),
            ("diagonal saps", diagonal),
            ("orthogonal saps", orthogonal),
            ("saps eliminating from a flank", flank_targets),
            (
                "saps sparing an immune piece inside their area",
                immune_spared,
            ),
        ] {
            assert!(count >= 10, "the corpus reached only {count} {what}");
        }
    }
}
