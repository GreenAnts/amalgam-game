//! Position corpora for the integration tests.
//!
//! Three sources, because each reaches something the others do not: random
//! dense clusters (the adjacency-driven rules -- passive eliminations,
//! abilities, wins -- fire constantly in them, and they are not necessarily
//! reachable in play, which is the point), the built-in scenario fixtures
//! (hand-authored, each isolating one rule) and ability-biased playouts from
//! those (real mid-game positions, *including positions in the middle of a
//! turn*, which `SearchPosition` accepts as roots and a start-of-turn fixture
//! never is).
//!
//! A test that samples a corpus asserts its own coverage (`AGENTS.md`,
//! "Testing requirements"): that the corpus actually reached the rule under
//! test, so that one that quietly stops doing so fails instead of passing
//! vacuously.

use std::ops::RangeInclusive;

use amalgam_engine::board::{GOLDEN_COORDS, STANDARD_COORDS};
use amalgam_engine::{turn, Action, Board, Coord, GameState, Phase, Piece, PieceKind, Rules, Side};
use amalgam_scenarios::{builtin_names, load_named};

use super::rng::Rng;

/// Every coordinate of the standard board, in a fixed order.
pub fn all_coords() -> Vec<Coord> {
    let mut coords: Vec<Coord> = STANDARD_COORDS
        .iter()
        .chain(GOLDEN_COORDS.iter())
        .map(|&(x, y)| Coord::new(x, y))
        .collect();
    coords.sort();
    coords.dedup();
    coords
}

/// A dense cluster of `pieces` pieces in a square window of the given radius
/// around a random coordinate, with a random side to move. Gems are weighted
/// up so ability pairs are common; the special pieces stay rare enough not to
/// crowd them out.
pub fn random_position(
    rng: &mut Rng,
    board: &Board,
    coords: &[Coord],
    pieces: RangeInclusive<usize>,
    radius: i32,
) -> GameState {
    let center = coords[rng.below(coords.len())];
    let mut window: Vec<Coord> = coords
        .iter()
        .copied()
        .filter(|c| (c.x - center.x).abs() <= radius && (c.y - center.y).abs() <= radius)
        .collect();
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Jade,
        PieceKind::Amalgam,
        PieceKind::Void,
        PieceKind::Portal,
    ];
    let wanted = pieces.start() + rng.below(pieces.end() - pieces.start() + 1);
    let count = wanted.min(window.len());
    let mut placed = Vec::new();
    for _ in 0..count {
        let coord = window.swap_remove(rng.below(window.len()));
        let side = if rng.below(2) == 0 {
            Side::Square
        } else {
            Side::Circle
        };
        placed.push((coord, Piece::new(kinds[rng.below(kinds.len())], side)));
    }
    let to_move = if rng.below(2) == 0 {
        Side::Square
    } else {
        Side::Circle
    };
    GameState::from_position(board, placed, to_move).expect("window coordinates are on the board")
}

/// Every built-in scenario, loaded under the standard rules.
pub fn scenario_states(rules: &Rules, board: &Board) -> Vec<(&'static str, GameState)> {
    builtin_names()
        .into_iter()
        .map(|name| {
            let state = load_named(name)
                .unwrap_or_else(|err| panic!("{name} failed to load: {err}"))
                .to_game_state_with_rules(board, rules)
                .unwrap_or_else(|err| panic!("{name} is not a valid position: {err}"));
            (name, state)
        })
        .collect()
}

/// Three steps in four, prefer any action but a plain move when one exists,
/// so the deep multi-stage turns (move, then launch, then an ability) are
/// reached instead of being drowned out by the far more numerous moves.
/// `actions` must not be empty.
pub fn pick_ability_biased<'a>(actions: &'a [Action], rng: &mut Rng) -> &'a Action {
    let non_moves: Vec<&Action> = actions
        .iter()
        .filter(|a| !matches!(a, Action::Move { .. }))
        .collect();
    if !non_moves.is_empty() && rng.below(4) != 0 {
        non_moves[rng.below(non_moves.len())]
    } else {
        &actions[rng.below(actions.len())]
    }
}

/// Play up to `max_actions` ability-biased random actions from `start` through
/// the authoritative `turn::apply_action` path, and return every `Playing`
/// position along the way -- the start included, mid-turn positions included.
pub fn playout(
    start: &GameState,
    rules: &Rules,
    board: &Board,
    rng: &mut Rng,
    max_actions: usize,
) -> Vec<GameState> {
    let mut state = start.clone();
    let mut visited = Vec::new();
    for _ in 0..max_actions {
        if state.phase() != Phase::Playing {
            break;
        }
        visited.push(state.clone());
        let side = state.current_side();
        let actions = turn::legal_actions(&state, rules, board, side);
        if actions.is_empty() {
            break;
        }
        let action = pick_ability_biased(&actions, rng).clone();
        turn::apply_action(&mut state, rules, board, side, action)
            .expect("an enumerated action applies");
    }
    visited
}

/// Every position reachable from `start` by one to `max_actions` actions of the
/// side to move that leave it *in the middle of its turn* -- the roots a bot is
/// asked about when it must choose a turn's next action, which `SearchPosition`
/// accepts and a start-of-turn fixture never is. A playout reaches few of them
/// (most moves end the turn on the spot), so this asks for them directly.
///
/// Positions where an action won the game, or handed the move over, are not
/// mid-turn and are left out.
pub fn mid_turn_states(
    start: &GameState,
    rules: &Rules,
    board: &Board,
    max_actions: usize,
) -> Vec<GameState> {
    let mut found = Vec::new();
    let mut frontier = vec![start.clone()];
    for _ in 0..max_actions {
        let mut next = Vec::new();
        for state in &frontier {
            let side = state.current_side();
            for action in turn::legal_actions(state, rules, board, side) {
                let mut child = state.clone();
                turn::apply_action(&mut child, rules, board, side, action)
                    .expect("an enumerated action applies");
                if child.phase() == Phase::Playing && child.current_side() == side {
                    found.push(child.clone());
                    next.push(child);
                }
            }
        }
        frontier = next;
    }
    found
}
