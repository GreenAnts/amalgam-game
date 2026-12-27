//! The board's occupants, keyed by coordinate.
//!
//! A [`PieceMap`] is a `HashMap<Coord, Piece>` that can be *read* like one (it
//! derefs to it, so every accessor and iterator keeps working) but cannot be
//! *written* like one: `insert` and `remove` are visible only to the `state`
//! module. The only writers are `GameState::place_piece` and
//! `GameState::remove_piece`, and both report each change to a
//! `MutationRecorder`. Making that a compile-time fact rather than a
//! convention is the point -- an undo journal, an incremental hash, or an
//! incremental evaluation can only be trusted if no code path can change a
//! piece behind its back, and "every writer remembered to call the
//! bookkeeping too" is exactly the kind of promise that quietly stops being
//! true.
//!
//! # The dense copy
//!
//! Beside the map sits a flat array with one slot for every coordinate of a
//! window around the centre, holding what the map holds for that coordinate.
//! A point lookup ([`PieceMap::at`], which is what `GameState::piece_at` and
//! `is_empty` are) reads the array instead of hashing the coordinate: the
//! rules ask "what stands here?" for every candidate square of every
//! enumeration, and hashing a `Coord` with the standard library's default
//! hasher (SipHash) was about half of all the instructions a depth-3 search
//! from the opening spent before this existed (callgrind). The map stays
//! because it is the public shape
//! (`GameState::pieces()` returns it) and the only structure that can hold a
//! piece anywhere at all.
//!
//! Two facts make the copy safe, and both are made structural rather than
//! promised:
//!
//! * **The copy cannot drift from the map.** The two fields are private to
//!   this module, and the only functions that write either are
//!   [`PieceMap::new`], [`PieceMap::insert`] and [`PieceMap::remove`], each of
//!   which updates both. Every other module, `GameState` included, can only
//!   read. (`mirror_matches_map` states the invariant as a check, and the
//!   test corpora that walk real games assert it after every transition and
//!   every undo.)
//! * **The window is a speed choice, not a limit.** A coordinate outside it
//!   is served by the map, so a piece anywhere -- the `editor_*` methods
//!   accept any coordinate, and `GameState::validate` exists to reject the
//!   ones off the board -- is read exactly as before. Only the speed of
//!   reading such a piece differs. `the_window_reaches_exactly_as_far_as_the_standard_board`
//!   keeps the window matched to the board, so a larger board makes a test
//!   fail instead of quietly losing the speed-up.

use crate::coord::Coord;
use crate::piece::Piece;
use std::collections::HashMap;
use std::fmt;

/// How far from the centre, on either axis, the dense copy reaches. The
/// standard board's outermost coordinates are this far out (see
/// `the_window_reaches_exactly_as_far_as_the_standard_board`).
const REACH: i32 = 12;
/// Slots along one side of the window.
const SIDE: usize = 2 * REACH as usize + 1;
/// Slots in the whole window.
const SLOTS: usize = SIDE * SIDE;

/// The slot of the dense copy that stands for `coord`, or `None` when `coord`
/// lies outside the window.
///
/// Adding `REACH` moves the window to `0..SIDE` on each axis, and reading the
/// sum as unsigned sends everything below the window to a huge number, so one
/// comparison per axis decides membership with no sign handling. The addition
/// wraps rather than overflows: `i32::MAX + REACH` lands in the negative
/// half and fails the same comparison, and no coordinate outside the window
/// can wrap *into* it, because wrapping addition is a bijection on `i32`: the
/// `SIDE` values that map into `0..SIDE` are exactly the window's.
#[inline(always)]
fn slot(coord: Coord) -> Option<usize> {
    let x = coord.x.wrapping_add(REACH) as u32 as usize;
    let y = coord.y.wrapping_add(REACH) as u32 as usize;
    if x < SIDE && y < SIDE {
        Some(y * SIDE + x)
    } else {
        None
    }
}

/// The board's occupants. See the module documentation.
#[derive(Clone)]
pub(crate) struct PieceMap {
    /// Every piece, wherever it stands: the authoritative record, and what
    /// `GameState::pieces()` shows.
    map: HashMap<Coord, Piece>,
    /// For each coordinate inside the window, what `map` holds for it. Never
    /// written except together with `map`.
    ///
    /// Boxed so that a `GameState` stays the size it was: it is moved around
    /// and embedded by value in other crates' types, and a 1.2 KB array
    /// inline would make every one of them that large (and trip
    /// `clippy::large_enum_variant` wherever one sits beside smaller
    /// variants). Reading it costs one more load of an address that stays in
    /// the cache; cloning it costs one allocation, which the map's own
    /// clone already pays.
    window: Box<[Option<Piece>; SLOTS]>,
}

impl PieceMap {
    /// A board with nothing on it.
    pub(super) fn new() -> Self {
        PieceMap {
            map: HashMap::new(),
            window: Box::new([None; SLOTS]),
        }
    }

    /// Put `piece` on `coord`, returning whatever stood there before.
    pub(super) fn insert(&mut self, coord: Coord, piece: Piece) -> Option<Piece> {
        if let Some(slot) = slot(coord) {
            self.window[slot] = Some(piece);
        }
        self.map.insert(coord, piece)
    }

    /// Clear `coord`, returning whatever stood there.
    pub(super) fn remove(&mut self, coord: Coord) -> Option<Piece> {
        if let Some(slot) = slot(coord) {
            self.window[slot] = None;
        }
        self.map.remove(&coord)
    }

    /// What stands on `coord`, if anything: exactly `self.get(&coord)`,
    /// without hashing the coordinate when it lies inside the window.
    #[inline]
    pub(crate) fn at(&self, coord: Coord) -> Option<&Piece> {
        match slot(coord) {
            Some(slot) => self.window[slot].as_ref(),
            None => self.map.get(&coord),
        }
    }

    /// Whether the dense copy says exactly what the map says: every piece of
    /// the map that lies inside the window is in its slot, and no slot holds
    /// anything the map does not. The invariant every read of [`at`](Self::at)
    /// depends on, stated as a check so the tests can assert it after every
    /// transition they make.
    ///
    /// It looks at each map entry once and each slot once and hashes nothing,
    /// so a corpus that walks hundreds of thousands of positions can afford
    /// to ask it at every one.
    #[cfg(test)]
    pub(crate) fn mirror_matches_map(&self) -> bool {
        let mut windowed_pieces = 0;
        for (&coord, &piece) in &self.map {
            if let Some(slot) = slot(coord) {
                windowed_pieces += 1;
                if self.window[slot] != Some(piece) {
                    return false;
                }
            }
        }
        // Each windowed piece found its own slot (distinct coordinates have
        // distinct slots), so a slot holding anything else would make the
        // occupied-slot count exceed the number of windowed pieces.
        self.window.iter().filter(|cell| cell.is_some()).count() == windowed_pieces
    }
}

impl std::ops::Deref for PieceMap {
    type Target = HashMap<Coord, Piece>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

// Equality and `Debug` describe the map alone. The dense copy is a function of
// it, so comparing or printing it would add nothing but 625 slots of noise.
impl PartialEq for PieceMap {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}

impl Eq for PieceMap {}

impl fmt::Debug for PieceMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.map, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{GOLDEN_COORDS, STANDARD_COORDS};
    use crate::piece::{PieceKind, Side};
    use std::collections::HashSet;

    fn piece(kind: PieceKind, side: Side) -> Piece {
        Piece::new(kind, side)
    }

    /// The coordinates the tests probe: a generous box around the window (so
    /// both edges and the ring just outside are covered), and the extremes of
    /// `i32`, where an unwrapped addition would overflow.
    fn probe_coords() -> Vec<Coord> {
        let reach = REACH + 4;
        let mut coords: Vec<Coord> = (-reach..=reach)
            .flat_map(|x| (-reach..=reach).map(move |y| Coord::new(x, y)))
            .collect();
        for &x in &[
            i32::MIN,
            i32::MIN + 11,
            -1_000,
            1_000,
            i32::MAX - 11,
            i32::MAX,
        ] {
            for &y in &[i32::MIN, -1_000, -12, 0, 12, 1_000, i32::MAX] {
                coords.push(Coord::new(x, y));
                coords.push(Coord::new(y, x));
            }
        }
        coords
    }

    #[test]
    fn the_window_reaches_exactly_as_far_as_the_standard_board() {
        let reach = GOLDEN_COORDS
            .iter()
            .chain(STANDARD_COORDS.iter())
            .map(|&(x, y)| x.abs().max(y.abs()))
            .max()
            .expect("the board has coordinates");
        assert_eq!(
            reach, REACH,
            "the dense window must cover the board and nothing more: a board that reaches \
             further would be read through the map, and one that reaches less wastes slots"
        );
    }

    #[test]
    fn every_coordinate_of_the_window_has_its_own_slot_and_nothing_else_has_one() {
        let mut seen = HashSet::new();
        for coord in probe_coords() {
            // Not `abs()`: `i32::MIN.abs()` overflows, and is one of the probes.
            let inside = (-REACH..=REACH).contains(&coord.x) && (-REACH..=REACH).contains(&coord.y);
            match slot(coord) {
                Some(index) => {
                    assert!(inside, "{coord} is outside the window but has a slot");
                    assert!(index < SLOTS, "{coord}: slot {index} is out of range");
                    assert!(seen.insert(index), "{coord}: slot {index} is shared");
                }
                None => assert!(!inside, "{coord} is inside the window but has no slot"),
            }
        }
        assert_eq!(seen.len(), SLOTS, "every slot is reachable");
    }

    #[test]
    fn reading_agrees_with_the_hash_map_at_every_probed_coordinate() {
        let mut pieces = PieceMap::new();
        // Pieces inside the window, on its edges, and outside it, so that
        // the slot path and the fall-back path are both read.
        let placed = [
            (Coord::new(0, 0), piece(PieceKind::Amalgam, Side::Square)),
            (Coord::new(-12, -12), piece(PieceKind::Void, Side::Circle)),
            (Coord::new(12, 12), piece(PieceKind::Portal, Side::Square)),
            (Coord::new(12, -12), piece(PieceKind::Ruby, Side::Circle)),
            (Coord::new(-12, 12), piece(PieceKind::Pearl, Side::Square)),
            (Coord::new(13, 0), piece(PieceKind::Amber, Side::Circle)),
            (Coord::new(0, -13), piece(PieceKind::Jade, Side::Square)),
            (
                Coord::new(1_000, -1_000),
                piece(PieceKind::Ruby, Side::Square),
            ),
            (
                Coord::new(i32::MAX, i32::MIN),
                piece(PieceKind::Jade, Side::Circle),
            ),
            (
                Coord::new(i32::MIN, 0),
                piece(PieceKind::Amber, Side::Square),
            ),
        ];
        for &(coord, p) in &placed {
            assert_eq!(pieces.insert(coord, p), None);
        }
        assert!(pieces.mirror_matches_map());
        for coord in probe_coords() {
            assert_eq!(
                pieces.at(coord),
                pieces.get(&coord),
                "at({coord}) disagrees with the map"
            );
        }
        for &(coord, p) in &placed {
            assert_eq!(pieces.at(coord), Some(&p), "{coord}");
        }
    }

    /// A deterministic stream of numbers for the randomized tests (the engine
    /// has no RNG dependency, on purpose).
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }
    }

    #[test]
    fn a_random_run_of_writes_keeps_the_window_equal_to_the_map_and_answers_like_a_plain_map() {
        let kinds = [
            PieceKind::Amalgam,
            PieceKind::Void,
            PieceKind::Portal,
            PieceKind::Ruby,
            PieceKind::Pearl,
            PieceKind::Amber,
            PieceKind::Jade,
        ];
        let mut rng = Lcg(0x5eed);
        let mut pieces = PieceMap::new();
        let mut model: HashMap<Coord, Piece> = HashMap::new();
        let (mut replaced, mut removed_present, mut removed_absent) = (0, 0, 0);
        let (mut inside, mut outside) = (0, 0);

        for step in 0..20_000 {
            // Mostly a box a little larger than the window, so inside, edge
            // and just-outside coordinates all come up often; now and then a
            // far-away or extreme one.
            let coord = match rng.below(20) {
                0 => Coord::new(i32::MAX - rng.below(3) as i32, rng.below(5) as i32 - 2),
                1 => Coord::new(i32::MIN + rng.below(3) as i32, 1_000 - rng.below(5) as i32),
                _ => Coord::new(rng.below(33) as i32 - 16, rng.below(33) as i32 - 16),
            };
            if slot(coord).is_some() {
                inside += 1;
            } else {
                outside += 1;
            }
            if rng.below(3) < 2 {
                let p = piece(
                    kinds[rng.below(7) as usize],
                    if rng.below(2) == 0 {
                        Side::Square
                    } else {
                        Side::Circle
                    },
                );
                let before = model.insert(coord, p);
                replaced += u32::from(before.is_some());
                assert_eq!(pieces.insert(coord, p), before, "step {step}: insert");
            } else {
                let before = model.remove(&coord);
                if before.is_some() {
                    removed_present += 1;
                } else {
                    removed_absent += 1;
                }
                assert_eq!(pieces.remove(coord), before, "step {step}: remove");
            }
            assert_eq!(pieces.at(coord), model.get(&coord), "step {step}: at");
            assert!(pieces.mirror_matches_map(), "step {step}: window vs map");
            if step % 500 == 0 {
                assert_eq!(*pieces, model, "step {step}: the map itself");
                for probe in probe_coords() {
                    assert_eq!(pieces.at(probe), model.get(&probe), "step {step}: {probe}");
                }
            }
        }
        assert_eq!(*pieces, model);
        // The run reached what it claims to test.
        assert!(
            inside > 1_000 && outside > 1_000,
            "{inside} inside, {outside} outside"
        );
        assert!(
            replaced > 100 && removed_present > 100 && removed_absent > 100,
            "{replaced} replacements, {removed_present} removals of a piece, \
             {removed_absent} removals of nothing"
        );
    }

    #[test]
    fn the_check_notices_each_way_the_window_can_disagree_with_the_map() {
        let ruby = piece(PieceKind::Ruby, Side::Square);
        let jade = piece(PieceKind::Jade, Side::Circle);
        let here = Coord::new(3, -4);
        let there = Coord::new(-7, 2);
        let slot_here = slot(here).unwrap();
        let slot_there = slot(there).unwrap();

        let mut healthy = PieceMap::new();
        healthy.insert(here, ruby);
        assert!(healthy.mirror_matches_map());

        // A piece the map has and the window lacks.
        let mut broken = healthy.clone();
        broken.window[slot_here] = None;
        assert!(!broken.mirror_matches_map(), "a missing slot");

        // The wrong piece in the right slot.
        let mut broken = healthy.clone();
        broken.window[slot_here] = Some(jade);
        assert!(!broken.mirror_matches_map(), "a wrong piece");

        // A piece the window has and the map lacks -- also when the counts of
        // pieces on each side happen to match, which is why the check compares
        // slot by slot and not only in total.
        let mut broken = healthy.clone();
        broken.window[slot_there] = Some(jade);
        assert!(!broken.mirror_matches_map(), "an extra slot");
        let mut broken = healthy.clone();
        broken.window[slot_here] = None;
        broken.window[slot_there] = Some(ruby);
        assert!(
            !broken.mirror_matches_map(),
            "the right count in the wrong place"
        );

        // A piece outside the window is not the window's business.
        let mut outside = PieceMap::new();
        outside.insert(Coord::new(40, 40), ruby);
        assert!(outside.mirror_matches_map());
    }

    #[test]
    fn equality_describes_the_map_alone_and_ignores_the_order_of_writes() {
        let a = piece(PieceKind::Ruby, Side::Square);
        let b = piece(PieceKind::Void, Side::Circle);
        let mut one = PieceMap::new();
        let mut other = PieceMap::new();
        one.insert(Coord::new(1, 1), a);
        one.insert(Coord::new(30, 30), b);
        other.insert(Coord::new(30, 30), b);
        other.insert(Coord::new(1, 1), a);
        assert_eq!(one, other);

        // A write and its undoing leave an equal map.
        other.insert(Coord::new(2, 2), a);
        assert_ne!(one, other);
        other.remove(Coord::new(2, 2));
        assert_eq!(one, other);

        // The same pieces at different coordinates are different boards.
        let mut moved = PieceMap::new();
        moved.insert(Coord::new(1, 2), a);
        moved.insert(Coord::new(30, 30), b);
        assert_ne!(one, moved);
    }

    #[test]
    fn debug_prints_the_map_and_not_the_window() {
        let mut pieces = PieceMap::new();
        pieces.insert(Coord::new(2, 3), piece(PieceKind::Jade, Side::Circle));
        let mut model = HashMap::new();
        model.insert(Coord::new(2, 3), piece(PieceKind::Jade, Side::Circle));
        assert_eq!(format!("{pieces:?}"), format!("{model:?}"));
    }

    #[test]
    fn a_clone_is_equal_and_independent_in_both_halves() {
        let ruby = piece(PieceKind::Ruby, Side::Square);
        let mut original = PieceMap::new();
        original.insert(Coord::new(5, 5), ruby);
        original.insert(Coord::new(-50, 5), ruby);
        let copy = original.clone();
        assert_eq!(original, copy);
        assert!(copy.mirror_matches_map());

        original.remove(Coord::new(5, 5));
        original.remove(Coord::new(-50, 5));
        assert_eq!(copy.at(Coord::new(5, 5)), Some(&ruby));
        assert_eq!(copy.at(Coord::new(-50, 5)), Some(&ruby));
        assert!(copy.mirror_matches_map() && original.mirror_matches_map());
        assert_ne!(original, copy);
    }
}
