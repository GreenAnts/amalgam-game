//! Search identity: what makes two positions "the same" to a search.
//!
//! A [`SearchKey`] is a 64-bit, Zobrist-style key over a position's
//! rules-relevant decision state. A table (transposition or otherwise) uses
//! it to recognise a position it has seen before, however it was reached.
//!
//! # What is in it, and what is not
//!
//! *In:* every piece (coordinate, kind, side); the side to move; the turn
//! stage; the coordinates moved this turn, as a **set** (the order they were
//! moved in cannot matter); and, once the game is over, the winner.
//!
//! *Out:* history and presentation; the shared turn counter (it counts
//! rounds elapsed and is not a property of the position, which is also why
//! `GameState::position_hash` leaves it out); setup bookkeeping (a search
//! never runs during `Setup`); the *method* by which a game was won; and,
//! for a finished game, the stale turn context a win leaves behind (winning
//! does not end the final turn, so nothing resets it). Identity must include
//! every property that can change future legal moves or outcomes and nothing
//! else, and a finished game has no future moves: its outcome is its winner.
//!
//! # Not the replay identity
//!
//! `GameState::position_hash` is the frozen replay identity: saved games
//! pin it, and it is a different concern from this one. For `Playing`
//! positions the two carry the same information and so partition positions
//! identically (the tests check that in both directions). For a finished
//! game this key is deliberately coarser, because it ignores the stale
//! context the replay identity still records.
//!
//! # Not scoped by ruleset
//!
//! A key says nothing about which rules the position is played under. What is
//! kept by key must therefore either live inside one borrow of a `Rules`, as
//! the search's transposition table does, or be scoped by the rules alongside
//! the key -- see `Rules::id` for how far that name can be relied on.
//!
//! # How the keys are made
//!
//! Classic Zobrist hashing XORs a precomputed table of random keys, one per
//! (coordinate, piece kind, side). A table needs dense coordinate indices,
//! which the board does not offer yet, so each key is instead derived on
//! demand by tagging its inputs and running them through a bijective 64-bit
//! mixer (the splitmix64 finalizer). The structure is unchanged -- an XOR of
//! per-(coordinate, kind, side) keys -- and so are the properties that matter:
//! deterministic across runs and platforms (no hasher state, no randomness),
//! dependency-free, and incrementally maintainable, because XOR is its own
//! inverse. Replacing the derivation with a table later is an internal
//! change behind `piece_key`.
//!
//! Only the piece part scales with the board, so only it is maintained
//! incrementally (see `SearchPosition`); the turn context is a handful of
//! mixes and is derived whenever the key is read, which means it can never
//! go stale.
//!
//! # A contract, not an implementation detail
//!
//! Every constant and every numeric code below is part of the identity.
//! Changing any of them changes every key, which invalidates anything that
//! stored one. The tests pin actual key values so that this can only happen
//! on purpose. Codes are never renumbered; a new enum variant takes the next
//! number (and the exhaustive matches make a forgotten one a compile error).

use std::fmt;

use crate::coord::Coord;
use crate::piece::{Piece, PieceKind, Side};
use crate::state::{GameState, Phase, TurnStage};

/// The search identity of a position. Opaque on purpose: it supports
/// equality and hashing, and [`as_u64`](SearchKey::as_u64) for indexing a
/// table. Being a distinct type, it cannot be mixed up with
/// `GameState::position_hash`, which is a different identity.
///
/// Sixty-four bits leave room for collisions in principle; a table should
/// handle them the way any hashed table does. It is not scoped by ruleset:
/// see the module documentation.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SearchKey(u64);

impl SearchKey {
    pub(super) fn new(raw: u64) -> Self {
        SearchKey(raw)
    }

    /// The raw 64 bits, for indexing a table.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

impl fmt::Debug for SearchKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SearchKey({:#018x})", self.0)
    }
}

/// The splitmix64 finalizer: a bijection on `u64` with strong avalanche
/// (every input bit affects about half the output bits), used to derive
/// each key from its tagged inputs.
const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

// Domain-separation tags: each family of keys (pieces, side, stage, moved
// coordinates, phase, winner) is derived under its own tag, so the families
// are unrelated functions of their inputs rather than variations on one
// another. That makes a coincidence between families an ordinary 64-bit
// chance, not a structural one -- and on the standard board there is none:
// `no_two_atomic_keys_share_a_value` checks every one.
const TAG_PIECE: u64 = mix64(1);
const TAG_SIDE: u64 = mix64(2);
const TAG_STAGE: u64 = mix64(3);
const TAG_MOVED: u64 = mix64(4);
const TAG_PLAYING: u64 = mix64(5);
const TAG_GAME_OVER: u64 = mix64(6);
const TAG_WINNER: u64 = mix64(7);

fn coord_bits(coord: Coord) -> u64 {
    (u64::from(coord.x as u32) << 32) | u64::from(coord.y as u32)
}

// Explicit codes, not `as` casts: a cast would tie every key to the order the
// variants happen to be declared in.
fn kind_code(kind: PieceKind) -> u64 {
    match kind {
        PieceKind::Amalgam => 1,
        PieceKind::Void => 2,
        PieceKind::Portal => 3,
        PieceKind::Ruby => 4,
        PieceKind::Pearl => 5,
        PieceKind::Amber => 6,
        PieceKind::Jade => 7,
    }
}

fn side_code(side: Side) -> u64 {
    match side {
        Side::Square => 1,
        Side::Circle => 2,
    }
}

fn stage_code(stage: TurnStage) -> u64 {
    match stage {
        TurnStage::Start => 1,
        TurnStage::PostPrimary => 2,
        TurnStage::PostLaunch => 3,
    }
}

/// The key of one piece on one coordinate. A position's piece key is the XOR
/// of this over every piece on the board.
pub(super) fn piece_key(coord: Coord, piece: Piece) -> u64 {
    mix64(
        mix64(TAG_PIECE ^ coord_bits(coord))
            ^ ((kind_code(piece.kind) << 8) | side_code(piece.side)),
    )
}

/// What a change of one cell does to the piece key: XOR out whatever was
/// there, XOR in whatever is there now (`None` contributes nothing). This is
/// the only place that arithmetic lives; both recorders that maintain the key
/// call it. Applying it twice cancels, which is exactly why undoing a change
/// and re-applying its inverse are the same operation.
pub(super) fn cell_delta(coord: Coord, old: Option<Piece>, new: Option<Piece>) -> u64 {
    old.map_or(0, |piece| piece_key(coord, piece)) ^ new.map_or(0, |piece| piece_key(coord, piece))
}

/// The piece key computed from scratch.
pub(super) fn pieces_key(state: &GameState) -> u64 {
    state
        .pieces
        .iter()
        .fold(0, |key, (&coord, &piece)| key ^ piece_key(coord, piece))
}

/// The turn-context part of the key, derived from the state's small scalar
/// fields whenever it is needed. `Phase::Setup` has no search identity: a
/// `SearchPosition` is never in it.
pub(super) fn context_key(state: &GameState) -> u64 {
    match state.phase {
        Phase::Playing => {
            // XORing a coordinate's key in twice cancels it out, so this fold
            // is order-independent only if `moved` never repeats one. True
            // by construction: every write site (turn.rs) assigns `moved`
            // either one coordinate (Move, Launch) or, for Swap, two that
            // are disjoint (`swap_options` puts each occupied coordinate
            // into an initiator or a partner list, never both), and
            // `GameState::validate` rejects a root that arrives with a
            // repeat -- that is what holds in a release build. Asserted here
            // as well, on every key, so a future write site that could break
            // it -- a new ability, or `moved` accumulating across a turn
            // instead of being replaced -- fails loudly under test instead
            // of silently dropping a coordinate from the identity.
            debug_assert!(
                state.turn.moved_is_distinct(),
                "context_key: `moved` contains a duplicate coordinate: {:?}",
                state.turn.moved
            );
            let moved = state
                .turn
                .moved
                .iter()
                .fold(0, |key, &coord| key ^ mix64(TAG_MOVED ^ coord_bits(coord)));
            TAG_PLAYING
                ^ mix64(TAG_SIDE ^ side_code(state.current_side))
                ^ mix64(TAG_STAGE ^ stage_code(state.turn.stage))
                ^ moved
        }
        // A finished game is identified by who won, and nothing else about
        // its turn: see the module documentation.
        Phase::GameOver => {
            let win = state
                .last_win
                .expect("a finished game records its win (`validate` checks this)");
            TAG_GAME_OVER ^ mix64(TAG_WINNER ^ side_code(win.winner))
        }
        Phase::Setup => unreachable!("a search position is never in the setup phase"),
    }
}

/// The whole key, computed from scratch. The oracle the incremental
/// maintenance must always agree with.
pub(super) fn fresh_key(state: &GameState) -> u64 {
    pieces_key(state) ^ context_key(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::{Board, STANDARD_COORDS};
    use crate::rules::Rules;
    use crate::test_support::{finished_game, launch_then_fire_position, the_launch};
    use crate::turn::apply_action;
    use crate::win::{WinMethod, WinResult};
    use std::collections::{BTreeMap, BTreeSet};

    fn variant(base: &GameState, edit: impl Fn(&mut GameState)) -> GameState {
        let mut state = base.clone();
        edit(&mut state);
        state
    }

    #[test]
    fn no_two_placements_share_a_key_and_none_is_zero() {
        let kinds = [
            PieceKind::Amalgam,
            PieceKind::Void,
            PieceKind::Portal,
            PieceKind::Ruby,
            PieceKind::Pearl,
            PieceKind::Amber,
            PieceKind::Jade,
        ];
        let mut keys = BTreeSet::new();
        let mut placements = 0;
        for &(x, y) in STANDARD_COORDS {
            for kind in kinds {
                for side in [Side::Square, Side::Circle] {
                    placements += 1;
                    let key = piece_key(Coord::new(x, y), Piece::new(kind, side));
                    assert_ne!(key, 0, "a zero key would make a piece invisible");
                    keys.insert(key);
                }
            }
        }
        assert_eq!(
            keys.len(),
            placements,
            "a collision between single placements"
        );
    }

    /// `cell_delta` is what the journal replays in both directions: XOR out
    /// whatever was in the cell, XOR in whatever is there now. Every write the
    /// engine makes today empties a cell before it fills one, so a piece that
    /// replaces another in place never reaches it through play -- which is
    /// why its arithmetic is pinned here instead of being left to the walks.
    #[test]
    fn a_cell_delta_is_what_leaves_xor_what_arrives() {
        let coord = Coord::new(3, -2);
        let ruby = Piece::new(PieceKind::Ruby, Side::Square);
        let pearl = Piece::new(PieceKind::Pearl, Side::Circle);
        let (ruby_key, pearl_key) = (piece_key(coord, ruby), piece_key(coord, pearl));
        assert_ne!(ruby_key, pearl_key);

        // A piece arriving or leaving is its own key; nothing changing is zero.
        assert_eq!(cell_delta(coord, None, Some(ruby)), ruby_key);
        assert_eq!(cell_delta(coord, Some(ruby), None), ruby_key);
        assert_eq!(cell_delta(coord, None, None), 0);
        assert_eq!(cell_delta(coord, Some(ruby), Some(ruby)), 0);

        // One piece replacing another in place takes both keys out and in:
        // XORed, not merged.
        assert_eq!(
            cell_delta(coord, Some(ruby), Some(pearl)),
            ruby_key ^ pearl_key
        );

        // A change and its inverse cancel, which is why undoing a change and
        // applying the opposite one are the same operation.
        assert_eq!(
            cell_delta(coord, Some(ruby), Some(pearl)) ^ cell_delta(coord, Some(pearl), Some(ruby)),
            0
        );
    }

    /// `moved` is folded in by XOR, so a repeated coordinate would cancel
    /// itself out of the key. `GameState::validate` keeps one from reaching a
    /// root; this assertion is the backstop for a write site that lets one
    /// arise mid-search, and a debug build is the only one that compiles it.
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "duplicate coordinate")]
    fn a_repeated_moved_coordinate_trips_the_assertion_in_context_key() {
        let board = Board::standard();
        let mut state = launch_then_fire_position(&board, true);
        state.turn.stage = TurnStage::PostPrimary;
        state.turn.moved = vec![Coord::new(0, 0), Coord::new(0, 0)];
        let _ = context_key(&state);
    }

    /// Every single-component key the identity is built from, across every
    /// family: one per (coordinate, kind, side) placement, one per coordinate
    /// as a moved coordinate, one each for the side to move, the stage and a
    /// finished game's winner, and the two phase tags. On the standard board
    /// no two of them are equal. That is what the domain-separation tags are
    /// for, so it is checked rather than assumed; the test above covers the
    /// placements alone.
    #[test]
    fn no_two_atomic_keys_share_a_value() {
        let kinds = [
            PieceKind::Amalgam,
            PieceKind::Void,
            PieceKind::Portal,
            PieceKind::Ruby,
            PieceKind::Pearl,
            PieceKind::Amber,
            PieceKind::Jade,
        ];
        let mut atoms: Vec<(String, u64)> = Vec::new();
        for &(x, y) in STANDARD_COORDS {
            let coord = Coord::new(x, y);
            for kind in kinds {
                for side in [Side::Square, Side::Circle] {
                    atoms.push((
                        format!("{kind:?} {side:?} at {coord:?}"),
                        piece_key(coord, Piece::new(kind, side)),
                    ));
                }
            }
            atoms.push((
                format!("moved {coord:?}"),
                mix64(TAG_MOVED ^ coord_bits(coord)),
            ));
        }
        for side in [Side::Square, Side::Circle] {
            atoms.push((
                format!("side to move {side:?}"),
                mix64(TAG_SIDE ^ side_code(side)),
            ));
            atoms.push((
                format!("winner {side:?}"),
                mix64(TAG_WINNER ^ side_code(side)),
            ));
        }
        for stage in [
            TurnStage::Start,
            TurnStage::PostPrimary,
            TurnStage::PostLaunch,
        ] {
            atoms.push((
                format!("stage {stage:?}"),
                mix64(TAG_STAGE ^ stage_code(stage)),
            ));
        }
        atoms.push(("the Playing tag".to_string(), TAG_PLAYING));
        atoms.push(("the GameOver tag".to_string(), TAG_GAME_OVER));

        let mut seen: BTreeMap<u64, &str> = BTreeMap::new();
        for (name, key) in &atoms {
            if let Some(other) = seen.insert(*key, name) {
                panic!("{name} and {other} share the key {key:#018x}");
            }
        }
        assert!(
            atoms.len() > 6_000,
            "the enumeration must actually be large"
        );
    }

    #[test]
    fn every_component_of_a_position_changes_its_key() {
        let board = Board::standard();
        let base = launch_then_fire_position(&board, true);
        let variants: Vec<(&str, GameState)> = vec![
            (
                "a piece's kind",
                variant(&base, |s| {
                    s.editor_set_piece(
                        Coord::new(0, 0),
                        Piece::new(PieceKind::Pearl, Side::Square),
                    );
                }),
            ),
            (
                "a piece's side",
                variant(&base, |s| {
                    s.editor_set_piece(Coord::new(0, 0), Piece::new(PieceKind::Jade, Side::Circle));
                }),
            ),
            (
                "a piece's coordinate",
                variant(&base, |s| {
                    s.editor_remove_piece(Coord::new(0, 0));
                    s.editor_set_piece(Coord::new(0, 1), Piece::new(PieceKind::Jade, Side::Square));
                }),
            ),
            (
                "a piece removed",
                variant(&base, |s| {
                    s.editor_remove_piece(Coord::new(0, 0));
                }),
            ),
            (
                "a piece added",
                variant(&base, |s| {
                    s.editor_set_piece(Coord::new(2, 2), Piece::new(PieceKind::Ruby, Side::Circle));
                }),
            ),
            (
                "the side to move",
                variant(&base, |s| s.current_side = Side::Circle),
            ),
            (
                "the stage and a moved coordinate",
                variant(&base, |s| {
                    s.turn.stage = TurnStage::PostPrimary;
                    s.turn.moved = vec![Coord::new(0, 0)];
                }),
            ),
            (
                "which coordinate moved",
                variant(&base, |s| {
                    s.turn.stage = TurnStage::PostPrimary;
                    s.turn.moved = vec![Coord::new(1, 0)];
                }),
            ),
            (
                "a second moved coordinate",
                variant(&base, |s| {
                    s.turn.stage = TurnStage::PostPrimary;
                    s.turn.moved = vec![Coord::new(0, 0), Coord::new(1, 0)];
                }),
            ),
            (
                "the stage alone",
                variant(&base, |s| {
                    s.turn.stage = TurnStage::PostLaunch;
                    s.turn.moved = vec![Coord::new(0, 0)];
                }),
            ),
            (
                "the phase",
                variant(&base, |s| {
                    s.phase = Phase::GameOver;
                    s.last_win = Some(WinResult {
                        winner: Side::Square,
                        method: WinMethod::Elimination,
                    });
                }),
            ),
        ];

        let mut seen = BTreeSet::new();
        seen.insert(fresh_key(&base));
        for (what, state) in &variants {
            assert!(
                seen.insert(fresh_key(state)),
                "changing {what} must give a key no other variant has"
            );
        }
    }

    #[test]
    fn history_and_the_turn_counter_are_not_part_of_the_key() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let mut played = launch_then_fire_position(&board, true);
        let launch = the_launch(&played, &rules, &board);
        apply_action(&mut played, &rules, &board, Side::Square, launch).unwrap();
        assert!(!played.history().is_empty());

        let without_history = played.clone_without_history();
        let later_round = variant(&without_history, |s| s.turn_number += 7);
        assert_eq!(fresh_key(&played), fresh_key(&without_history));
        assert_eq!(fresh_key(&later_round), fresh_key(&without_history));
        // The replay identity leaves both out too: same information, on purpose.
        assert_eq!(played.position_hash(), without_history.position_hash());
        assert_eq!(later_round.position_hash(), without_history.position_hash());
    }

    #[test]
    fn moved_coordinates_are_a_set_not_a_sequence() {
        let board = Board::standard();
        let base = launch_then_fire_position(&board, true);
        let (a, b) = (Coord::new(0, 0), Coord::new(1, 0));
        let ab = variant(&base, |s| {
            s.turn.stage = TurnStage::PostPrimary;
            s.turn.moved = vec![a, b];
        });
        let ba = variant(&base, |s| {
            s.turn.stage = TurnStage::PostPrimary;
            s.turn.moved = vec![b, a];
        });
        assert_eq!(fresh_key(&ab), fresh_key(&ba));
        assert_eq!(
            ab.position_hash(),
            ba.position_hash(),
            "the replay identity sorts them too"
        );
    }

    #[test]
    fn a_finished_game_is_identified_by_its_pieces_and_its_winner_alone() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let finished = finished_game(&rules, &board);
        assert_eq!(finished.phase(), Phase::GameOver);
        let win = finished.last_win().expect("a finished game has a win");

        // The same pieces and winner, with a different stale turn context...
        let tidied = variant(&finished, |s| {
            s.turn.stage = TurnStage::Start;
            s.turn.moved.clear();
        });
        // `flipped` is hand-made on purpose: a win does not flip the side to
        // move, so no reachable finished game has a stale side that differs
        // from this one, and only a synthetic variant can show the key
        // ignores it.
        let flipped = variant(&finished, |s| s.current_side = win.winner.opposite());
        assert_eq!(fresh_key(&tidied), fresh_key(&finished));
        assert_eq!(fresh_key(&flipped), fresh_key(&finished));
        // ...is one position to a search, though the replay identity -- which
        // records that context -- tells them apart. That is the difference
        // between the two, and it is deliberate.
        assert_ne!(tidied.position_hash(), finished.position_hash());
        assert_ne!(flipped.position_hash(), finished.position_hash());

        // How the game was won is not part of it either -- including by
        // resignation, which no arrangement of the pieces explains. The
        // replay identity, unlike the key, does record the method.
        assert_eq!(win.method, WinMethod::Elimination);
        for method in [WinMethod::ReachedGoal, WinMethod::Resignation] {
            let other_method = variant(&finished, |s| {
                s.last_win = Some(WinResult {
                    winner: win.winner,
                    method,
                });
            });
            assert_eq!(fresh_key(&other_method), fresh_key(&finished), "{method:?}");
            assert_ne!(
                other_method.position_hash(),
                finished.position_hash(),
                "{method:?}: the replay identity records how the game was won"
            );
        }

        // A different winner, or different pieces, is a different position.
        let other_winner = variant(&finished, |s| {
            s.last_win = Some(WinResult {
                winner: win.winner.opposite(),
                method: win.method,
            });
        });
        let other_pieces = variant(&finished, |s| {
            s.editor_set_piece(Coord::new(2, 2), Piece::new(PieceKind::Ruby, Side::Circle));
        });
        assert_ne!(fresh_key(&other_winner), fresh_key(&finished));
        assert_ne!(fresh_key(&other_pieces), fresh_key(&finished));
    }

    /// Pinned on purpose. Every constant and code in this module is part of
    /// the identity; if one of these fails, a key changed. That is a contract
    /// change to be made deliberately and re-pinned, never loosened here.
    #[test]
    fn keys_are_deterministic_and_pinned() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let start = launch_then_fire_position(&board, true);
        assert_eq!(
            fresh_key(&start),
            fresh_key(&start.clone()),
            "a pure function"
        );
        let (got_start, got_finished) =
            (fresh_key(&start), fresh_key(&finished_game(&rules, &board)));
        assert!(
            got_start == PINNED_START && got_finished == PINNED_FINISHED,
            "pin these: start={got_start:#018x} finished={got_finished:#018x}"
        );
    }

    const PINNED_START: u64 = 0x5f8e_29ea_8ac4_500f;
    const PINNED_FINISHED: u64 = 0x09e4_1e46_a668_065c;
}
