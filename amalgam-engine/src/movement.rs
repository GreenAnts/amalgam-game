use crate::board::Board;
use crate::coord::{Coord, DIRECTIONS};
use crate::piece::PieceKind;
use crate::rules::{set_has, PhaseRule, Rules};
use crate::state::GameState;
use std::collections::HashSet;

/// Every coordinate a piece at `from` could legally move to right now,
/// combining plain adjacency, golden-line jumps, phase moves, and nexus
/// moves.
///
/// Ownership-agnostic on purpose: this does not check whose turn it is or
/// who owns the piece at `from`, only board geometry. Whose piece it is
/// allowed to move is a turn-sequencing concern, layered on top later --
/// mirrors the reference implementation's split between a
/// (ownership-agnostic) `MovementSystem` and the turn orchestrator that
/// enforces whose piece it is.
pub fn legal_destinations(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    from: Coord,
) -> HashSet<Coord> {
    let mut found = Vec::new();
    legal_destinations_into(state, rules, board, from, &mut found);
    found.into_iter().collect()
}

/// The one implementation of [`legal_destinations`]: replace what `out` holds
/// with the destinations, ascending and each once. Move enumeration keeps one
/// buffer for every piece, where a set per piece was a large part of a
/// search's time (plan Section 22).
pub(crate) fn legal_destinations_into(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    from: Coord,
    out: &mut Vec<Coord>,
) {
    out.clear();
    let piece = match state.piece_at(from) {
        Some(p) => *p,
        None => return,
    };

    let golden_restricted = set_has(&rules.movement.restricted_to_golden, piece.kind);
    let mut offer = |to: Coord| {
        if is_legal_landing(state, board, to, golden_restricted) {
            out.push(to);
        }
    };

    // Plain adjacency.
    for &dir in DIRECTIONS.iter() {
        offer(from.step(dir));
    }

    // Golden-line jump.
    if set_has(&rules.movement.uses_golden_line_movement, piece.kind) {
        for &to in board.golden_line_neighbors(from) {
            offer(to);
        }
    }

    // Phase moves: one attempt per direction.
    let phase_rule = rules.movement.phase_rule(piece.kind);
    for &dir in DIRECTIONS.iter() {
        if let Some(landing) = phase_move_landing(state, from, dir, phase_rule) {
            offer(landing);
        }
    }

    // Nexus moves.
    for nexus_coord in nexus_positions(state, rules, from) {
        for &dir in DIRECTIONS.iter() {
            let to = nexus_coord.step(dir);
            if to != from {
                offer(to);
            }
        }
    }

    // More than one kind of movement can reach a square.
    out.sort_unstable();
    out.dedup();
}

/// True if `from` currently has a legal destination at `to`.
pub fn is_legal_destination(
    state: &GameState,
    rules: &Rules,
    board: &Board,
    from: Coord,
    to: Coord,
) -> bool {
    legal_destinations(state, rules, board, from).contains(&to)
}

/// A coordinate is a legal landing spot if it's on the board, empty, and
/// (for a golden-restricted mover) golden. This one check applies
/// uniformly across all four movement categories above -- the reference
/// implementation applies the same golden restriction to a portal's plain
/// adjacency, phase-move landings, and nexus-move landings alike (golden
/// line jumps land on golden coordinates inherently, since the golden-line
/// graph only ever connects golden coordinates to each other).
fn is_legal_landing(
    state: &GameState,
    board: &Board,
    coord: Coord,
    golden_restricted: bool,
) -> bool {
    board.is_on_board(coord)
        && state.is_empty(coord)
        && (!golden_restricted || board.is_golden(coord))
}

/// Where a phase move in direction `dir` from `from` would land, if
/// anywhere: one step past the end of a contiguous run of coordinates
/// (starting immediately adjacent to `from`) that `phase_rule` allows
/// phasing through. `None` if the immediately adjacent coordinate isn't
/// phaseable -- a phase move needs at least one coordinate to phase
/// across. Does not itself check the landing coordinate is on the board,
/// empty, or golden-legal; callers combine this with `is_legal_landing`.
fn phase_move_landing(
    state: &GameState,
    from: Coord,
    dir: (i32, i32),
    phase_rule: &PhaseRule,
) -> Option<Coord> {
    let mut current = from;
    let mut phased_at_least_once = false;

    loop {
        let next = current.step(dir);
        match state.piece_at(next) {
            Some(occupant) if can_phase_through(phase_rule, occupant.kind) => {
                current = next;
                phased_at_least_once = true;
            }
            _ => break,
        }
    }

    if phased_at_least_once {
        Some(current.step(dir))
    } else {
        None
    }
}

fn can_phase_through(rule: &PhaseRule, occupant_kind: PieceKind) -> bool {
    match rule {
        PhaseRule::None => false,
        PhaseRule::ThroughAny => true,
        PhaseRule::Through(kinds) => set_has(kinds, occupant_kind),
    }
}

/// Coordinates that count as "nexus positions" relative to a piece at
/// `from`: a nexus forms between two *adjacent* nexus-capable pieces (any
/// side) whose (kind, side) differ, where the first of the pair is itself
/// adjacent to `from`. Both members of every such pair are included
/// (excluding `from` itself).
///
/// Ownership-agnostic by design, matching the reference implementation:
/// the comparison is on full piece identity (kind *and* side), so two
/// pieces of the same kind but opposite sides do form a nexus, and neither
/// nexus piece needs to belong to whoever owns the piece at `from`.
///
/// Each coordinate comes out once. Both members of a pair lie within two steps
/// of `from` on each axis, so a bit apiece for the 5 by 5 block around it
/// holds the set.
fn nexus_positions(state: &GameState, rules: &Rules, from: Coord) -> impl Iterator<Item = Coord> {
    let bit = |coord: Coord| 1u32 << ((coord.y - from.y + 2) * 5 + (coord.x - from.x + 2));
    let mut found = 0u32;

    for &dir1 in DIRECTIONS.iter() {
        let first_coord = from.step(dir1);
        let first_piece = match state.piece_at(first_coord) {
            Some(p) => *p,
            None => continue,
        };
        if !set_has(&rules.movement.nexus_capable, first_piece.kind) {
            continue;
        }

        for &dir2 in DIRECTIONS.iter() {
            let second_coord = first_coord.step(dir2);
            if second_coord == from {
                continue;
            }
            let second_piece = match state.piece_at(second_coord) {
                Some(p) => *p,
                None => continue,
            };
            if !set_has(&rules.movement.nexus_capable, second_piece.kind) {
                continue;
            }
            if first_piece == second_piece {
                continue;
            }

            found |= bit(first_coord) | bit(second_coord);
        }
    }

    std::iter::from_fn(move || {
        if found == 0 {
            return None;
        }
        let index = found.trailing_zeros() as i32;
        found &= found - 1;
        Some(from.offset(index % 5 - 2, index / 5 - 2))
    })
}
