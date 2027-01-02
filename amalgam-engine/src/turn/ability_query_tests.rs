//! What the four abilities offer after a given move, and the yes-or-no
//! question asked in place of those lists when a turn might end.
//!
//! The list and the question share one walk per ability, so holding them to
//! each other alone would not notice the walk asking the wrong thing about a
//! move. The expectation here starts from the options offered when nothing has
//! moved and keeps those that each ability's rule, written out a second time,
//! makes relevant.

use super::*;
use crate::piece::PieceKind;
use crate::test_support::{random_position, Rng};
use std::collections::BTreeMap;
use std::fmt::Debug;

/// Why a moved coordinate makes an option worth offering.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// A member of the pair is what moved.
    Member,
    /// The amplifying kind moved into the place this ability watches.
    Amplifier,
    /// The piece about to be launched is what moved.
    Launched,
}

type Tally = BTreeMap<(&'static str, &'static str), usize>;

fn stands(state: &GameState, coord: Coord, kind: PieceKind) -> bool {
    state
        .piece_at(coord)
        .is_some_and(|piece| piece.kind == kind)
}

/// Fire and Wave: a member, or the amplifier one step past either end.
fn ray_rule(state: &GameState, pair: (Coord, Coord), kind: PieceKind, m: Coord) -> Option<Why> {
    let (a, b) = pair;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let past_an_end = m == Coord::new(b.x + dx, b.y + dy) || m == Coord::new(a.x - dx, a.y - dy);
    if m == a || m == b {
        Some(Why::Member)
    } else {
        (past_an_end && stands(state, m, kind)).then_some(Why::Amplifier)
    }
}

/// Sap: a member, or the amplifier anywhere strictly between them.
fn sap_rule(state: &GameState, pair: (Coord, Coord), kind: PieceKind, m: Coord) -> Option<Why> {
    let (a, b) = pair;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let between = (1..dx.abs().max(dy.abs()))
        .any(|i| m == Coord::new(a.x + i * dx.signum(), a.y + i * dy.signum()));
    if m == a || m == b {
        Some(Why::Member)
    } else {
        (between && stands(state, m, kind)).then_some(Why::Amplifier)
    }
}

/// Launch: a member, the amplifier next to either member, or the piece that
/// would be launched.
fn launch_rule(state: &GameState, option: &LaunchOption, kind: PieceKind, m: Coord) -> Option<Why> {
    let (a, b) = option.pair;
    if m == a || m == b {
        Some(Why::Member)
    } else if (m.is_adjacent(a) || m.is_adjacent(b)) && stands(state, m, kind) {
        Some(Why::Amplifier)
    } else {
        (m == option.launched_from).then_some(Why::Launched)
    }
}

/// Hold one ability's list and its answer to the question, `offered`, to
/// `rule`, and return the list expected.
fn check<T: Clone + PartialEq + Debug>(
    name: &'static str,
    unfiltered: &[T],
    offered: (Vec<T>, bool),
    moved: &[Coord],
    rule: impl Fn(&T, Coord) -> Option<Why>,
    tally: &mut Tally,
    context: &str,
) -> Vec<T> {
    let (listed, has) = offered;
    let mut expected = Vec::new();
    for option in unfiltered {
        let why: Vec<Option<Why>> = moved.iter().map(|&m| rule(option, m)).collect();
        if !moved.is_empty() && why.iter().all(Option::is_none) {
            *tally.entry((name, "left out")).or_default() += 1;
            continue;
        }
        expected.push(option.clone());

        let reasons: Vec<Why> = why.iter().flatten().copied().collect();
        if !reasons.is_empty() && reasons.iter().all(|&r| r == Why::Amplifier) {
            *tally.entry((name, "only by the amplifier")).or_default() += 1;
        }
        if !reasons.is_empty() && reasons.iter().all(|&r| r == Why::Launched) {
            *tally
                .entry((name, "only by the launched piece"))
                .or_default() += 1;
        }
        if matches!(why[..], [None, Some(_)]) {
            *tally
                .entry((name, "only by the second coordinate"))
                .or_default() += 1;
        }
    }

    assert_eq!(listed, expected, "{context}: {name} after {moved:?}");
    assert_eq!(
        has,
        !expected.is_empty(),
        "{context}: {name} exists after {moved:?}"
    );
    expected
}

#[test]
fn the_abilities_offered_after_a_move_follow_their_relevance_rules() {
    let rules = Rules::standard();
    let board = Board::standard();
    let (abilities, mut tally) = (&rules.abilities, Tally::new());

    for seed in 0..2000u64 {
        let mut rng = Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let state = random_position(&mut rng, &board);
        let mut coords: Vec<Coord> = state.pieces.keys().copied().collect();
        coords.sort_unstable();

        // Nothing moved, every single piece, and some pairs of pieces, as
        // after a swap.
        let mut moves: Vec<Vec<Coord>> = vec![Vec::new()];
        moves.extend(coords.iter().map(|&c| vec![c]));
        for _ in 0..12 {
            let first = coords[rng.below(coords.len())];
            let second = coords[rng.below(coords.len())];
            moves.push(vec![first, second]);
        }

        for side in [Side::Square, Side::Circle] {
            let mine = SidePieces::of(&state, side);
            let all_fires = fire_options_after(&state, &rules, &board, &mine, &[]);
            let all_waves = wave_options_after(&state, &rules, &board, &mine, &[]);
            let all_saps = sap_options_after(&state, &rules, &board, &mine, &[]);
            let all_launches = launch_options_after(&state, &rules, &board, &mine, &[]);

            for moved in &moves {
                let context = format!("seed {seed} {side:?}");
                let fires = check(
                    "fire",
                    &all_fires,
                    (
                        fire_options_after(&state, &rules, &board, &mine, moved),
                        has_fire_option(&state, &rules, &board, &mine, moved),
                    ),
                    moved,
                    |o, m| ray_rule(&state, o.pair, abilities.fire.amplifier_kind, m),
                    &mut tally,
                    &context,
                );
                let waves = check(
                    "wave",
                    &all_waves,
                    (
                        wave_options_after(&state, &rules, &board, &mine, moved),
                        has_wave_option(&state, &rules, &board, &mine, moved),
                    ),
                    moved,
                    |o, m| ray_rule(&state, o.pair, abilities.wave.amplifier_kind, m),
                    &mut tally,
                    &context,
                );
                let saps = check(
                    "sap",
                    &all_saps,
                    (
                        sap_options_after(&state, &rules, &board, &mine, moved),
                        has_sap_option(&state, &rules, &board, &mine, moved),
                    ),
                    moved,
                    |o, m| sap_rule(&state, o.pair, abilities.sap.amplifier_kind, m),
                    &mut tally,
                    &context,
                );
                let launches = check(
                    "launch",
                    &all_launches,
                    (
                        launch_options_after(&state, &rules, &board, &mine, moved),
                        has_launch_option(&state, &rules, &board, &mine, moved),
                    ),
                    moved,
                    |o, m| launch_rule(&state, o, abilities.launch.amplifier_kind, m),
                    &mut tally,
                    &context,
                );

                // The question a turn ends on. A launch counts until one has
                // been used.
                if moved.is_empty() {
                    continue;
                }
                let others = !(fires.is_empty() && waves.is_empty() && saps.is_empty());
                let mut after = state.clone();
                after.turn.moved = moved.clone();
                for (stage, launch_counts) in [
                    (TurnStage::PostPrimary, true),
                    (TurnStage::PostLaunch, false),
                ] {
                    after.turn.stage = stage;
                    let expected = others || (launch_counts && !launches.is_empty());
                    assert_eq!(
                        any_ability_available(&after, &rules, &board, side),
                        expected,
                        "{context}: {stage:?} after {moved:?}"
                    );
                    if !others && !launches.is_empty() {
                        *tally.entry(("launch", "the only thing left")).or_default() += 1;
                    }
                }
            }
        }
    }

    for name in ["fire", "wave", "sap", "launch"] {
        for case in [
            "left out",
            "only by the amplifier",
            "only by the second coordinate",
        ] {
            assert!(
                tally.contains_key(&(name, case)),
                "the corpus never reached: {name} {case}"
            );
        }
    }
    for case in ["only by the launched piece", "the only thing left"] {
        assert!(
            tally.contains_key(&("launch", case)),
            "the corpus never reached: launch {case}"
        );
    }
}
