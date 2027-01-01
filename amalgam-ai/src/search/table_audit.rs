//! Every entry a search leaves in its table, checked by itself against a fresh
//! search of the same position with no table: what it says must be true of that
//! position at the depth it names, from the table's root side. A right answer at
//! the root does not show this, since a wrong entry can go unread, or be read
//! where it happens not to matter.

use std::collections::{HashMap, HashSet};

use amalgam_engine::PieceKind::{self, Amalgam, Amber, Jade, Pearl, Portal, Ruby, Void};
use amalgam_engine::Side::{Circle, Square};
use amalgam_engine::{
    ActionList, Board, Coord, GameState, Phase, Piece, Rules, SearchKey, SearchPosition, Side,
    TurnStage,
};
use amalgam_scenarios::load_named;

use super::*;
use crate::eval::BasicEvaluator;
use crate::score::{Evaluation, ScoreKind};

/// The same score seen from the other side: a win is a loss as far off.
fn mirrored(score: Score) -> Score {
    match score.kind() {
        ScoreKind::Heuristic(value) => Score::from(Evaluation::clamped(-i64::from(value.get()))),
        ScoreKind::Win { in_actions } => Score::loss_in(in_actions),
        ScoreKind::Loss { in_actions } => Score::win_in(in_actions),
    }
}

/// How many entries of each sort were checked.
#[derive(Debug, Default)]
struct Tally {
    exact: u32,
    lower: u32,
    upper: u32,
    results: u32,
    other_side_to_move: u32,
    mid_turn: u32,
}

/// Two searches of one position, checked together: one that ran to the end and
/// one a budget stopped partway.
struct Audit<'a, 'e> {
    searchers: [&'a Searcher<'e, BasicEvaluator>; 2],
    /// What a fresh search says of a position at some number of turns.
    fresh: HashMap<(SearchKey, u32), Score>,
    seen: HashSet<(usize, SearchKey, u32)>,
    tally: Tally,
}

impl Audit<'_, '_> {
    /// Every position within `remaining` turns of this one, `ply` actions from
    /// the root.
    fn walk(&mut self, position: &mut SearchPosition<'_>, remaining: u32, ply: u32) {
        if ply > 0 {
            self.check(position);
        }
        if position.phase() == Phase::GameOver || remaining == 0 {
            return;
        }
        let mover = position.side_to_move();
        let mut actions = ActionList::new();
        position.list_legal_actions(&mut actions);
        for index in 0..actions.len() {
            let token = position.apply_listed(&actions, index);
            let turns = remaining - u32::from(position.side_to_move() != mover);
            self.walk(position, turns, ply + 1);
            position.undo(token);
        }
    }

    fn check(&mut self, position: &mut SearchPosition<'_>) {
        for which in 0..self.searchers.len() {
            self.check_one(position, which);
        }
    }

    fn check_one(&mut self, position: &mut SearchPosition<'_>, which: usize) {
        let searcher = self.searchers[which];
        // Read as from the position itself: the form a fresh search of it gives.
        let Some(entry) = searcher.table.get(position.key(), 0) else {
            return;
        };
        if !self.seen.insert((which, position.key(), entry.turns)) {
            return;
        }
        let root_side = searcher.root_side;
        let value = *self
            .fresh
            .entry((position.key(), entry.turns))
            .or_insert_with(|| {
                let turns = Depth::new(entry.turns).expect("at least one turn");
                let config = SearchConfig {
                    table: TableSize::Off,
                    ..SearchConfig::new(turns)
                };
                let found = search(position, searcher.evaluator, config).expect("being played");
                if position.side_to_move() == root_side {
                    found.score
                } else {
                    mirrored(found.score)
                }
            });
        let holds = match entry.bound {
            Bound::Exact => value == entry.score,
            Bound::Lower => value >= entry.score,
            Bound::Upper => value <= entry.score,
        };
        assert!(
            holds,
            "an entry says {:?} {} at {} turns, a search says {value}: {:?}",
            entry.bound,
            entry.score,
            entry.turns,
            position.to_game_state()
        );

        match entry.bound {
            Bound::Exact => self.tally.exact += 1,
            Bound::Lower => self.tally.lower += 1,
            Bound::Upper => self.tally.upper += 1,
        }
        self.tally.results += u32::from(entry.score.is_terminal());
        self.tally.other_side_to_move += u32::from(position.side_to_move() != root_side);
        self.tally.mid_turn += u32::from(position.turn_stage() != TurnStage::Start);
    }
}

fn build(board: &Board, pieces: &[(i32, i32, PieceKind, Side)], to_move: Side) -> GameState {
    GameState::from_position(
        board,
        pieces
            .iter()
            .map(|&(x, y, kind, side)| (Coord::new(x, y), Piece::new(kind, side))),
        to_move,
    )
    .expect("on the board, on distinct squares")
}

/// A few pieces close together near the centre, where they can reach each
/// other: two to five of them, from a fixed seed.
fn crowd(board: &Board, seed: u64) -> GameState {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut below = |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    let kinds = [Ruby, Pearl, Amber, Jade, Amalgam, Void, Portal];
    let mut pieces: Vec<(i32, i32, PieceKind, Side)> = Vec::new();
    let wanted = 2 + below(4) as usize;
    while pieces.len() < wanted {
        let (x, y) = (below(5) as i32 - 2, below(5) as i32 - 2);
        if pieces.iter().all(|&(a, b, ..)| (a, b) != (x, y)) {
            let kind = kinds[below(kinds.len() as u64) as usize];
            let side = [Square, Circle][below(2) as usize];
            pieces.push((x, y, kind, side));
        }
    }
    build(board, &pieces, [Square, Circle][below(2) as usize])
}

#[test]
fn every_entry_a_search_leaves_is_true_of_its_position() {
    let rules = Rules::standard();
    let board = Board::standard();
    let scenario = |name: &str| {
        load_named(name)
            .expect("a built-in scenario")
            .to_game_state_with_rules(&board, &rules)
            .expect("a valid position")
    };
    // (position, depth): deep enough that lines meet, small enough to walk in
    // full.
    let mut cases = vec![
        (
            build(
                &board,
                &[
                    (0, 0, Ruby, Square),
                    (2, 0, Pearl, Circle),
                    (3, 0, Ruby, Circle),
                ],
                Square,
            ),
            4,
        ),
        (
            build(
                &board,
                &[
                    (0, 0, Jade, Square),
                    (1, 0, Jade, Square),
                    (3, 0, Ruby, Square),
                    (-4, 1, Ruby, Square),
                    (0, -3, Pearl, Circle),
                    (5, 5, Pearl, Circle),
                ],
                Square,
            ),
            3,
        ),
        (scenario("tactic_forced_defense"), 3),
        (scenario("tactic_poisoned_capture"), 3),
        (scenario("tactic_swap_capture"), 3),
    ];
    cases.extend((0..24).map(|seed| (crowd(&board, seed), 4)));

    let evaluator = BasicEvaluator::default();
    let mut total = Tally::default();
    for (state, depth) in cases {
        let mut position = SearchPosition::new(&state, &rules, &board).expect("being played");
        let turns = Depth::new(depth).expect("at least one turn");
        let config = SearchConfig::new(turns);
        let mut searcher = Searcher::new(&position, &evaluator, config).expect("being played");
        // As an iterative search does: shallower walks first, the table kept.
        let mut nodes = 0;
        for shallower in 1..=depth {
            let shallower = Depth::new(shallower).expect("at least one turn");
            let result = searcher.walk(&mut position, shallower);
            nodes = result.expect("nothing limits this walk").stats.nodes;
        }
        // The deepest walk by itself, stopped halfway: a node it did not finish
        // has nothing to say.
        let mut stopped = Searcher::new(&position, &evaluator, config).expect("being played");
        stopped.limit(Some(nodes / 2), None);
        assert!(stopped.walk(&mut position, turns).is_err());

        let mut audit = Audit {
            searchers: [&searcher, &stopped],
            fresh: HashMap::new(),
            seen: HashSet::new(),
            tally: Tally::default(),
        };
        audit.walk(&mut position, depth, 0);
        let tally = audit.tally;
        total.exact += tally.exact;
        total.lower += tally.lower;
        total.upper += tally.upper;
        total.results += tally.results;
        total.other_side_to_move += tally.other_side_to_move;
        total.mid_turn += tally.mid_turn;
    }
    eprintln!("{total:?}");
    assert!(total.exact > 100 && total.lower > 100 && total.upper > 100);
    assert!(total.results > 100, "no results were stored");
    assert!(total.other_side_to_move > 100);
    assert!(total.mid_turn > 0, "no entry for a turn partway through");
}
