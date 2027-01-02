//! Varied, reproducible places to start a game from: a random legal setup,
//! made through the engine's setup phase, then a few random turns by each side.
//!
//! Deterministic players repeat one game from one position, so games from one
//! opening say little (plan Section 26). The random setups owe nothing to the
//! retired `standard` layout or to another track's hand-picked setups, which
//! would move every figure measured here whenever they changed.

use amalgam_engine::setup::place_gem;
use amalgam_engine::{turn, Board, Coord, GameState, Phase, PieceKind, Rules};

use crate::rng::Rng;

/// How many random turns each side takes after setup.
pub const RANDOM_TURNS_EACH: u32 = 2;

/// How often to try the random turns again when one of them takes a piece.
const TRIES: u32 = 100;

/// The opening numbered `number` of the series `seed` names: a random setup,
/// or one of `starts` taken in turn, then the random turns. It is at the start
/// of a turn if its start was, and the random turns take nothing from either
/// side.
///
/// `None` if no try could be played out, as from a start that is not in play
/// or where pieces cannot move without taking one another.
pub fn opening(
    rules: &Rules,
    board: &Board,
    starts: &[GameState],
    seed: u64,
    number: u32,
) -> Option<GameState> {
    // Spread neighbouring seeds and numbers far apart before they meet.
    let mut rng = Rng::new(
        seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ u64::from(number).wrapping_mul(0xD6E8_FEB8_6659_FD93),
    );
    // A random turn can take a piece, which would lean the opening one way:
    // try again, further along the same sequence.
    (0..TRIES).find_map(|_| {
        let mut state = match starts.len() {
            0 => random_setup(rules, &mut rng),
            n => starts[number as usize % n].clone(),
        };
        random_turns(&mut state, rules, board, &mut rng).then_some(state)
    })
}

/// A finished setup with every gem on a random square of its side's region.
fn random_setup(rules: &Rules, rng: &mut Rng) -> GameState {
    let mut state = GameState::new(rules);
    while state.phase() == Phase::Setup {
        let side = state.current_side();
        let mut squares: Vec<Coord> = rules.setup.placement_regions[&side]
            .iter()
            .copied()
            .filter(|&square| state.is_empty(square))
            .collect();
        // The region is a hash set, whose order changes from run to run.
        squares.sort();
        let kinds: Vec<PieceKind> = rules
            .pieces
            .gem_kinds
            .iter()
            .copied()
            .filter(|&kind| {
                let placed = state.setup().placed.get(&(side, kind)).copied();
                placed.unwrap_or(0) < rules.setup.count_per_gem_kind
            })
            .collect();
        let kind = kinds[rng.below(kinds.len())];
        let square = squares[rng.below(squares.len())];
        place_gem(&mut state, rules, side, kind, square)
            .expect("a free square of the side's region and a gem it has left");
    }
    state
}

/// Play `RANDOM_TURNS_EACH` turns for each side. False if one of them took a
/// piece, ended the game or found a side with nothing to play.
fn random_turns(state: &mut GameState, rules: &Rules, board: &Board, rng: &mut Rng) -> bool {
    for _ in 0..2 * RANDOM_TURNS_EACH {
        let side = state.current_side();
        while state.current_side() == side {
            let actions = turn::legal_actions(state, rules, board, side);
            if actions.is_empty() {
                return false;
            }
            let action = actions[rng.below(actions.len())].clone();
            let outcome = turn::apply_action(state, rules, board, side, action)
                .expect("an action the engine listed");
            if !outcome.eliminated.is_empty() || outcome.win.is_some() {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use amalgam_engine::TurnStage;

    #[test]
    fn the_same_seed_and_number_give_the_same_opening() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let first = opening(&rules, &board, &[], 7, 3).unwrap();
        assert_eq!(opening(&rules, &board, &[], 7, 3).unwrap(), first);
    }

    /// Every opening is a whole game's pieces at the start of Square's turn,
    /// and no two of a series, or of two series, are alike.
    #[test]
    fn openings_are_whole_and_all_different() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let mut seen = std::collections::HashSet::new();
        let full = GameState::new(&rules).pieces().len() + rules.total_setup_placements() as usize;
        for seed in [1, 2] {
            for number in 0..20 {
                let state = opening(&rules, &board, &[], seed, number).unwrap();
                state.validate(&rules, &board).expect("a valid position");
                assert_eq!(state.phase(), Phase::Playing);
                assert_eq!(state.turn().stage, TurnStage::Start);
                assert_eq!(state.current_side(), rules.play_first_side);
                assert_eq!(state.pieces().len(), full);
                assert!(
                    seen.insert(state.position_hash()),
                    "seed {seed}, number {number} repeats an earlier opening"
                );
            }
        }
    }

    #[test]
    fn given_starts_are_taken_in_turn() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let starts = [
            opening(&rules, &board, &[], 1, 0).unwrap(),
            opening(&rules, &board, &[], 1, 1).unwrap(),
        ];
        // Numbers 0 and 2 share a start and 1 has the other; the random turns
        // still set all three apart.
        let from_starts: Vec<u64> = (0..3)
            .map(|number| opening(&rules, &board, &starts, 1, number).unwrap())
            .map(|state| state.position_hash())
            .collect();
        assert_ne!(from_starts[0], from_starts[1]);
        assert_ne!(from_starts[0], from_starts[2]);
        assert!(!from_starts.contains(&starts[0].position_hash()));
    }

    /// A start that cannot be played from is an answer, not an endless loop.
    #[test]
    fn a_start_that_is_not_in_play_gives_no_opening() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let setting_up = [GameState::new(&rules)];
        assert_eq!(opening(&rules, &board, &setting_up, 1, 0), None);
    }
}
