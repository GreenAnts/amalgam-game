//! The evaluator contract (`Evaluator`'s documentation; plan Section 12) checked
//! over corpora of positions.
//!
//! The unit tests beside `BasicEvaluator` pin each feature on small hand-built
//! positions. What they cannot say is that the contract holds on the positions
//! nobody thought of: dense clusters, positions reached in play, positions in the
//! middle of a turn. A contract violation there would not fail any one search
//! test, it would make the search quietly wrong -- an evaluator that favoured a
//! side would tilt every line, one that depended on hash order would make a bot
//! play differently from one run to the next -- so each clause is checked
//! directly, for the production evaluator, for one with deliberately lopsided
//! weights (a contract that held only for the default weights would not be a
//! contract) and for the ten-points-a-piece evaluator the search tests use.

mod common;

use amalgam_ai::{BasicEvaluator, Evaluation, Evaluator, Score, ScoreKind, Weights};
use amalgam_engine::{Board, Coord, GameState, Piece, PieceKind, Rules, SearchPosition, Side};

use common::corpus::{all_coords, mid_turn_states, playout, random_position, scenario_states};
use common::rng::Rng;
use common::{describe, entries, half_turn, shuffled, PieceCount};

/// The evaluators under test, with names for a failure message.
fn evaluators() -> Vec<(&'static str, Box<dyn Evaluator>)> {
    // Every weight different, and far from the defaults: the goal piece worth
    // more than the whole wildcard, progress worth more than a gem.
    let lopsided = Weights {
        standard_piece: 7,
        wildcard_piece: 400,
        goal_piece: 1_000,
        exempt_piece: 1,
        goal_progress_per_step: 90,
        goal_range: 30,
    };
    vec![
        ("basic", Box::new(BasicEvaluator::default())),
        ("lopsided", Box::new(BasicEvaluator::new(lopsided))),
        ("piece count", Box::new(PieceCount)),
    ]
}

fn value(
    evaluator: &dyn Evaluator,
    state: &GameState,
    rules: &Rules,
    board: &Board,
    perspective: Side,
) -> Evaluation {
    let position = SearchPosition::new(state, rules, board).expect("a playing position");
    evaluator.evaluate(&position, perspective)
}

/// Every kind of position an evaluator is asked about: random clusters from
/// empty to crowded, what ability-biased play reaches from every built-in
/// scenario, and the positions in the middle of a turn (an evaluator is only
/// ever called at a turn boundary by the search, but the contract does not say
/// so, and a caller may ask about any position).
fn corpus(rules: &Rules, board: &Board, rng: &mut Rng) -> Vec<GameState> {
    let coords = all_coords();
    let mut states = Vec::new();
    for _ in 0..150 {
        states.push(random_position(rng, board, &coords, 0..=12, 4));
    }
    for (_, start) in scenario_states(rules, board) {
        states.extend(playout(&start, rules, board, rng, 12));
    }
    for _ in 0..40 {
        let start = random_position(rng, board, &coords, 3..=9, 3);
        states.extend(mid_turn_states(&start, rules, board, 2).into_iter().take(2));
    }
    states
}

/// `evaluate(p, s)` is exactly the negation of `evaluate(p, s.opposite())`.
#[test]
fn every_evaluation_is_exactly_the_negation_of_the_opponents() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut rng = Rng::new(0x005E_A2C4_0020);
    let states = corpus(&rules, &board, &mut rng);

    let mut nonzero = 0u64;
    let (mut positive, mut negative) = (0u64, 0u64);
    for (name, evaluator) in evaluators() {
        for state in &states {
            let square = value(evaluator.as_ref(), state, &rules, &board, Side::Square);
            let circle = value(evaluator.as_ref(), state, &rules, &board, Side::Circle);
            assert_eq!(square.get(), -circle.get(), "{name}: {}", describe(state));
            nonzero += (square.get() != 0) as u64;
            positive += (square.get() > 0) as u64;
            negative += (square.get() < 0) as u64;
        }
    }
    assert!(
        nonzero > 300,
        "an evaluator that says 0 about everything proves nothing: {nonzero}"
    );
    assert!(positive > 100 && negative > 100, "{positive} {negative}");
}

/// A position evaluates the same however its pieces were put on the board: the
/// iteration order of the hash map holding them is not part of the position.
#[test]
fn an_evaluation_does_not_depend_on_the_order_the_pieces_were_inserted_in() {
    let rules = Rules::standard();
    let board = Board::standard();
    let coords = all_coords();
    let mut rng = Rng::new(0x005E_A2C4_0021);

    let mut rebuilt_in_a_new_order = 0u64;
    for index in 0..150 {
        let state = random_position(&mut rng, &board, &coords, 2..=12, 4);
        let listed = entries(&state);
        for (name, evaluator) in evaluators() {
            let expected = [Side::Square, Side::Circle]
                .map(|side| value(evaluator.as_ref(), &state, &rules, &board, side));
            for _ in 0..3 {
                let other = shuffled(&board, &listed, state.current_side(), &mut rng);
                rebuilt_in_a_new_order += (entries(&other) != listed) as u64;
                let got = [Side::Square, Side::Circle]
                    .map(|side| value(evaluator.as_ref(), &other, &rules, &board, side));
                assert_eq!(got, expected, "{name} (position {index})");
            }
        }
    }
    assert!(
        rebuilt_in_a_new_order > 500,
        "the rebuilt maps mostly iterated in the same order: {rebuilt_in_a_new_order}"
    );
}

/// The evaluator is a pure function of its inputs: asking twice gives one answer.
#[test]
fn an_evaluation_is_the_same_every_time_it_is_asked() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut rng = Rng::new(0x005E_A2C4_0022);
    let states = corpus(&rules, &board, &mut rng);
    for (name, evaluator) in evaluators() {
        for state in &states {
            let position = SearchPosition::new(state, &rules, &board).expect("a playing position");
            let key = position.key();
            for side in [Side::Square, Side::Circle] {
                let first = evaluator.evaluate(&position, side);
                let second = evaluator.evaluate(&position, side);
                assert_eq!(first, second, "{name}: {}", describe(state));
            }
            assert_eq!(position.key(), key);
        }
    }
}

/// An evaluation is a heuristic: it is always in the heuristic band, below every
/// win and above every loss, whatever the weights are. The band is a property of
/// the type, so this is a check that nothing found a way around the type.
#[test]
fn an_evaluation_never_outranks_a_result() {
    let rules = Rules::standard();
    let board = Board::standard();
    let mut rng = Rng::new(0x005E_A2C4_0023);
    let states = corpus(&rules, &board, &mut rng);
    let slowest_win = Score::win_in(100_000);
    let slowest_loss = Score::loss_in(100_000);

    // Weights so large that nearly every sum overflows the band: the cases where
    // saturation is what keeps an evaluation below a result. The others never get
    // near it, so without these the clamp would not be exercised here at all.
    let extreme = Weights {
        standard_piece: i32::MAX,
        wildcard_piece: i32::MAX,
        goal_piece: i32::MAX,
        exempt_piece: i32::MAX,
        goal_progress_per_step: i32::MAX,
        goal_range: i32::MAX,
    };
    let mut every = evaluators();
    every.push(("extreme", Box::new(BasicEvaluator::new(extreme))));

    let mut saturated = 0u64;
    for (name, evaluator) in every {
        for state in &states {
            for side in [Side::Square, Side::Circle] {
                let evaluation = value(evaluator.as_ref(), state, &rules, &board, side);
                assert!(evaluation.get().abs() <= Evaluation::MAX, "{name}");
                saturated += (evaluation.get().abs() == Evaluation::MAX) as u64;
                let score = Score::from(evaluation);
                assert_eq!(score.kind(), ScoreKind::Heuristic(evaluation), "{name}");
                assert!(score < slowest_win && score > slowest_loss, "{name}");
            }
        }
    }
    assert!(
        saturated > 300,
        "the clamp was hardly exercised: {saturated}"
    );
}

/// The sides are the same game. In a position that is its own half-turn image --
/// every piece of one side matched by the same kind of piece of the other at the
/// negated coordinate -- neither side is ahead, so each is worth exactly nothing
/// to the other. An evaluator that gave either side an edge (the wrong goal for a
/// side, a feature counted for one side only) would not come out at zero.
///
/// The positions are built from one half of the board: a random set of pieces on
/// squares with `x > 0` (or `x = 0` and `y > 0`), as Square's, and their images
/// as Circle's. The mid-board squares, where a piece would be its own image, are
/// never used.
#[test]
fn a_position_that_is_its_own_half_turn_image_is_worth_nothing_to_either_side() {
    let rules = Rules::standard();
    let board = Board::standard();
    let half: Vec<Coord> = all_coords()
        .into_iter()
        .filter(|c| c.x > 0 || (c.x == 0 && c.y > 0))
        .collect();
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Amalgam,
        PieceKind::Void,
        PieceKind::Portal,
    ];
    let mut rng = Rng::new(0x005E_A2C4_0024);

    let mut with_a_goal_piece = 0u64;
    for _ in 0..200 {
        let count = 1 + rng.below(9);
        let mut free = half.clone();
        let mut one_side = Vec::new();
        for _ in 0..count.min(free.len()) {
            let coord = free.swap_remove(rng.below(free.len()));
            one_side.push((
                coord,
                Piece::new(kinds[rng.below(kinds.len())], Side::Square),
            ));
        }
        let lone = GameState::from_position(&board, one_side, Side::Square).expect("on the board");
        let mut both = entries(&lone);
        both.extend(entries(&half_turn(&lone, &board)));
        let state = GameState::from_position(&board, both, Side::Square)
            .expect("an image never shares a square with its original");
        with_a_goal_piece += state
            .pieces()
            .values()
            .any(|piece| piece.kind == rules.pieces.goal_kind) as u64;

        for (name, evaluator) in evaluators() {
            for side in [Side::Square, Side::Circle] {
                assert_eq!(
                    value(evaluator.as_ref(), &state, &rules, &board, side).get(),
                    0,
                    "{name}, {side:?}: {}",
                    describe(&state)
                );
            }
        }
    }
    assert!(
        with_a_goal_piece > 50,
        "goal pieces need to be in play: {with_a_goal_piece}"
    );
}

/// More material is never worse: adding a piece of a side to a position cannot
/// lower that side's evaluation, nor raise the opponent's -- for any kind of
/// piece, whatever the weights, because every weight is positive and a piece
/// only ever adds to its own side's features (a goal piece's progress included).
#[test]
fn an_extra_piece_never_lowers_its_own_sides_evaluation() {
    let rules = Rules::standard();
    let board = Board::standard();
    let coords = all_coords();
    let kinds = [
        PieceKind::Ruby,
        PieceKind::Pearl,
        PieceKind::Amber,
        PieceKind::Jade,
        PieceKind::Amalgam,
        PieceKind::Void,
        PieceKind::Portal,
    ];
    let mut rng = Rng::new(0x005E_A2C4_0025);

    let mut raised = 0u64;
    let mut checked = 0u64;
    for _ in 0..120 {
        let state = random_position(&mut rng, &board, &coords, 1..=10, 4);
        let listed = entries(&state);
        let free: Vec<Coord> = coords
            .iter()
            .copied()
            .filter(|c| !listed.iter().any(|(at, _)| at == c))
            .collect();
        let coord = free[rng.below(free.len())];
        let kind = kinds[rng.below(kinds.len())];
        let owner = if rng.below(2) == 0 {
            Side::Square
        } else {
            Side::Circle
        };

        let mut more = listed.clone();
        more.push((coord, Piece::new(kind, owner)));
        let bigger = GameState::from_position(&board, more, state.current_side())
            .expect("a free square on the board");

        for (name, evaluator) in evaluators() {
            let before = value(evaluator.as_ref(), &state, &rules, &board, owner);
            let after = value(evaluator.as_ref(), &bigger, &rules, &board, owner);
            assert!(
                after >= before,
                "{name}: a {kind:?} for {owner:?} at {coord:?} lowered {} to {}; {}",
                before.get(),
                after.get(),
                describe(&state)
            );
            let other = owner.opposite();
            let theirs_before = value(evaluator.as_ref(), &state, &rules, &board, other);
            let theirs_after = value(evaluator.as_ref(), &bigger, &rules, &board, other);
            assert!(theirs_after <= theirs_before, "{name}");
            raised += (after > before) as u64;
            checked += 1;
        }
    }
    assert!(raised > checked / 2, "{raised} of {checked}");
}
