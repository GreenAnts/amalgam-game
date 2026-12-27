//! The reference minimax (`common/reference.rs`) checked against positions
//! worked out by hand.
//!
//! The reference is what the production search is measured against, so it has
//! to be trustworthy in its own right, and "it agrees with the search" is not
//! enough for that: two implementations can share a misreading. Each test here
//! builds a tiny position, derives the answer on paper -- the working is in the
//! comments -- and requires the reference to reach exactly it. The positions are
//! sparse on purpose (a piece or two a side, no ability pairs, no nexus-capable
//! kinds), so every legal action can be counted from the map and nothing
//! happens that the comment does not mention.
//!
//! Leaves are judged by `PieceCount`, ten points a piece, so that every
//! heuristic value below is a sum one can do in one's head and none depends on
//! `BasicEvaluator`'s weights. A win or a loss is the engine's own result, from
//! the point of view of the side to move at the root, and its distance is
//! counted in atomic actions from the root.
//!
//! The geometry used: the board is a dense grid of points inside an octagon-like
//! outline, so a point well inside it has all eight neighbours and only points
//! near the rim have fewer (the tip, (12, 0), has three). Each position asserts
//! the action counts its working relies on, so a miscount in a comment fails
//! here instead of quietly shifting a number.

mod common;

use amalgam_ai::{Evaluation, Score};
use amalgam_engine::PieceKind::Ruby;
use amalgam_engine::Side::{Circle, Square};
use amalgam_engine::{turn, Action, Board, Coord, GameState, Rules};

use common::reference::{minimax, Counts, Outcome};
use common::{build, positions, PieceCount};

fn standard() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

/// A heuristic value: what `PieceCount` says, as a `Score`.
fn points(value: i32) -> Score {
    Score::from(Evaluation::clamped(i64::from(value)))
}

fn step(from: (i32, i32), to: (i32, i32)) -> Action {
    Action::Move {
        from: Coord::new(from.0, from.1),
        to: Coord::new(to.0, to.1),
    }
}

fn actions(state: &GameState, rules: &Rules, board: &Board) -> Vec<Action> {
    turn::legal_actions(state, rules, board, state.current_side())
}

/// The facts every outcome must satisfy whatever the position: the best value is
/// the best of the root values, the chosen action is the first to have it, and
/// the root values list the root's legal actions in the engine's order.
fn assert_outcome_is_coherent(outcome: &Outcome, legal: &[Action]) {
    let listed: Vec<&Action> = outcome.root_values.iter().map(|(a, _)| a).collect();
    let expected: Vec<&Action> = legal.iter().collect();
    assert_eq!(
        listed, expected,
        "the root values must be one per legal action, in canonical order"
    );
    match outcome.root_values.iter().map(|(_, v)| *v).max() {
        Some(best) => {
            assert_eq!(outcome.score, best);
            let first = outcome
                .root_values
                .iter()
                .find(|(_, v)| *v == best)
                .map(|(a, _)| a.clone());
            assert_eq!(outcome.best_action, first, "ties go to the first action");
        }
        None => assert_eq!(outcome.best_action, None),
    }
    assert_eq!(outcome.counts.nodes(), 1 + outcome.counts.atomic_actions);
}

// ---------------------------------------------------------------------------
// A step onto the goal.
// ---------------------------------------------------------------------------

/// Square's Void is one step from Square's goal -- (0, 6), where Circle's
/// Amalgam starts -- and Circle's only piece is a Pearl on the far side of the
/// board, which cannot matter within these depths.
///
/// The Void has eight steps (every neighbour of (0, 5) is on the board). In the
/// engine's order, which sorts by destination, they are (-1,4) (-1,5) (-1,6)
/// (0,4) (0,6) (1,4) (1,5) (1,6): the winning step is the fifth, so the answer
/// is not simply "the first action".
///
/// Depth 1: the winning step ends the game at distance 1 (it is not a completed
/// turn, because a win leaves the side to move alone); each of the other seven
/// ends the turn and is judged by `PieceCount`: a Void against a Pearl, so 0.
/// Depth 2 adds Circle's reply under each of those seven: the Pearl at (8, 0)
/// has all eight steps, none of which can reach anything.
#[test]
fn a_step_onto_the_goal_wins_in_one_action() {
    let (rules, board) = standard();
    assert_eq!(rules.goal_coord(Square), Some(Coord::new(0, 6)));
    let state = positions::step_onto_goal(&board, Square);

    let legal = actions(&state, &rules, &board);
    assert_eq!(legal.len(), 8);
    assert_eq!(legal[4], step((0, 5), (0, 6)));

    let one = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&one, &legal);
    assert_eq!(one.score, Score::win_in(1));
    assert_eq!(one.best_action, Some(step((0, 5), (0, 6))));
    for (index, (_, value)) in one.root_values.iter().enumerate() {
        let expected = if index == 4 {
            Score::win_in(1)
        } else {
            points(0)
        };
        assert_eq!(*value, expected, "root action {index}");
    }
    assert_eq!(
        one.counts,
        Counts {
            atomic_actions: 8,
            completed_turns: 7,
            terminal_nodes: 1,
            horizon_leaves: 7,
            no_action_nodes: 0,
        }
    );

    // The pieces a Circle reply could involve are all eight steps of the Pearl:
    // check that, then the totals that follow from it.
    let circle_to_move = positions::step_onto_goal(&board, Circle);
    assert_eq!(actions(&circle_to_move, &rules, &board).len(), 8);

    let two = minimax(&state, &rules, &board, &PieceCount, 2);
    assert_outcome_is_coherent(&two, &legal);
    assert_eq!(
        two.score,
        Score::win_in(1),
        "a win is still a win a turn deeper"
    );
    assert_eq!(two.best_action, Some(step((0, 5), (0, 6))));
    assert_eq!(
        two.counts,
        Counts {
            atomic_actions: 8 + 7 * 8,
            completed_turns: 7 + 7 * 8,
            terminal_nodes: 1,
            horizon_leaves: 7 * 8,
            no_action_nodes: 0,
        }
    );
}

// ---------------------------------------------------------------------------
// A loss that cannot be avoided, and how far off it is.
// ---------------------------------------------------------------------------

/// Circle's Void is one step from Circle's goal, (0, -5) to (0, -6), and
/// Square's only piece, a Ruby at the centre, can get nowhere near it: every
/// Square step is answered by that winning step. So every root action has the
/// same value, a loss at distance 2 (Square's step, then Circle's), and the
/// answer is the first action in the engine's order.
///
/// At depth 1 the same position is merely level: the Ruby against the Void, 0
/// whichever step Square takes -- the loss is not visible from there -- and at
/// depth 3 it is the same loss, because Circle simply wins at its first
/// opportunity and the minimizing side takes the shortest loss for Square.
#[test]
fn a_win_the_opponent_cannot_be_stopped_is_a_loss_at_distance_two() {
    let (rules, board) = standard();
    assert_eq!(rules.goal_coord(Circle), Some(Coord::new(0, -6)));
    let state = positions::unstoppable_loss(&board, Square);

    let legal = actions(&state, &rules, &board);
    assert_eq!(
        legal.len(),
        8,
        "every neighbour of the centre is on the board"
    );
    assert_eq!(legal[0], step((0, 0), (-1, -1)));
    let circle_to_move = positions::unstoppable_loss(&board, Circle);
    assert_eq!(
        actions(&circle_to_move, &rules, &board).len(),
        8,
        "and so is every neighbour of (0, -5)"
    );

    let one = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&one, &legal);
    assert_eq!(one.score, points(0));
    assert_eq!(one.best_action, Some(step((0, 0), (-1, -1))));
    assert_eq!(
        one.counts,
        Counts {
            atomic_actions: 8,
            completed_turns: 8,
            terminal_nodes: 0,
            horizon_leaves: 8,
            no_action_nodes: 0,
        }
    );

    // Depth 2: under each of the eight Square steps, Circle has eight steps; one
    // of them wins (a terminal, not a completed turn) and seven are leaves.
    let two = minimax(&state, &rules, &board, &PieceCount, 2);
    assert_outcome_is_coherent(&two, &legal);
    assert_eq!(two.score, Score::loss_in(2));
    assert_eq!(two.best_action, Some(step((0, 0), (-1, -1))));
    assert!(two.root_values.iter().all(|(_, v)| *v == Score::loss_in(2)));
    assert_eq!(
        two.counts,
        Counts {
            atomic_actions: 8 + 8 * 8,
            completed_turns: 8 + 8 * 7,
            terminal_nodes: 8,
            horizon_leaves: 8 * 7,
            no_action_nodes: 0,
        }
    );

    let three = minimax(&state, &rules, &board, &PieceCount, 3);
    assert_eq!(three.score, Score::loss_in(2));
    assert_eq!(three.best_action, Some(step((0, 0), (-1, -1))));
}

// ---------------------------------------------------------------------------
// A turn of more than one action.
// ---------------------------------------------------------------------------

/// Square has two Rubies side by side, (0,0) and (1,0), and Circle a lone Pearl
/// at (3, 3), on neither of the pair's rays. Nothing can be fired at the start.
/// Stepping the Ruby at (1, 0) to (1, 1) makes a diagonal pair, (0,0)-(1,1),
/// whose ray passes (2, 2) and reaches (3, 3), so the turn goes on into a second
/// stage -- a Fire (or an EndTurn) -- instead of ending with the step.
///
/// No other first step does that. After each, the pair is either not adjacent
/// (a Ruby leaving the other behind) or has no ray that reaches the Pearl: the
/// Pearl is on the diagonal through (0,0) and (1,1) and on no other line a pair
/// of neighbouring points here could share. So of the fourteen first actions
/// (seven steps for each Ruby: all eight neighbours of its point, less the one
/// the other Ruby holds), thirteen end the turn at once and one,
/// `(1,0) -> (1,1)`, offers a second action.
///
/// Firing takes Circle's only piece, which wins by elimination: a win at
/// distance 2, and only at depth 1, where the whole of Square's turn is looked
/// at: the depth counts *turns*, not actions, so a turn of two actions still
/// costs one level.
#[test]
fn a_turn_of_two_actions_is_one_level_of_depth() {
    let (rules, board) = standard();
    let state = positions::two_action_turn(&board);

    // Seven steps for each Ruby, and nothing to fire yet.
    let legal = actions(&state, &rules, &board);
    assert_eq!(legal.len(), 14);
    assert!(legal.iter().all(|a| matches!(a, Action::Move { .. })));
    let winning_first = step((1, 0), (1, 1));
    assert_eq!(
        legal.iter().position(|a| *a == winning_first),
        Some(7 + 3),
        "seven steps from (0,0), then (0,-1) (0,1) (1,-1) from (1,0), then this one"
    );

    // The turn really goes on after that step, with exactly a Fire and an EndTurn.
    let mut after = state.clone();
    turn::apply_action(&mut after, &rules, &board, Square, winning_first.clone()).unwrap();
    assert_eq!(
        after.current_side(),
        Square,
        "the same side still has the move"
    );
    let second = actions(&after, &rules, &board);
    assert_eq!(second.len(), 2);
    assert!(matches!(second[0], Action::Fire(_)));
    assert_eq!(second[1], Action::EndTurn);

    let outcome = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&outcome, &legal);
    assert_eq!(outcome.score, Score::win_in(2));
    assert_eq!(outcome.best_action, Some(winning_first.clone()));
    for (action, value) in &outcome.root_values {
        // Every other first action leaves two Rubies and a Pearl: +10.
        let expected = if *action == winning_first {
            Score::win_in(2)
        } else {
            points(10)
        };
        assert_eq!(*value, expected, "{action:?}");
    }
    // Thirteen one-action turns; the fourteenth continues with two actions, one
    // of which (the Fire) ends the game and one (EndTurn) ends the turn.
    assert_eq!(
        outcome.counts,
        Counts {
            atomic_actions: 14 + 2,
            completed_turns: 13 + 1,
            terminal_nodes: 1,
            horizon_leaves: 13 + 1,
            no_action_nodes: 0,
        }
    );
}

/// The same position with a second Circle piece (a Pearl far away at (-9, -3),
/// out of every ray's range and nowhere near anything). Now the Fire does
/// not win, and what it is worth is what stands on the board when the *turn*
/// ends: two Rubies against one Pearl, +10 -- not the 0 a position in the middle
/// of the turn would show (two against two, the Pearl still standing). That is
/// the point of counting depth in turns: a leaf is never judged mid-turn.
///
/// Every other first action leaves two against two: 0.
#[test]
fn a_leaf_is_judged_where_the_turn_ends_not_in_the_middle_of_it() {
    let (rules, board) = standard();
    let state = positions::two_action_turn_without_a_win(&board);
    let legal = actions(&state, &rules, &board);
    assert_eq!(legal.len(), 14);

    let outcome = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&outcome, &legal);
    assert_eq!(outcome.score, points(10));
    assert_eq!(outcome.best_action, Some(step((1, 0), (1, 1))));
    for (action, value) in &outcome.root_values {
        let expected = if *action == step((1, 0), (1, 1)) {
            points(10)
        } else {
            points(0)
        };
        assert_eq!(*value, expected, "{action:?}");
    }
    // The Fire ends the turn (it is not a win here), so both continuations are
    // completed turns: thirteen one-action turns and the two ways to finish the
    // fourteenth.
    assert_eq!(
        outcome.counts,
        Counts {
            atomic_actions: 14 + 2,
            completed_turns: 13 + 2,
            terminal_nodes: 0,
            horizon_leaves: 13 + 2,
            no_action_nodes: 0,
        }
    );
}

// ---------------------------------------------------------------------------
// The longest turn: three actions.
// ---------------------------------------------------------------------------

/// A turn can take three actions -- a primary action, a Launch, an ability -- and
/// still costs one level of depth. Square has a pair of Jades at (0,0) and (1,0),
/// a Ruby at (3,0), a second Ruby at (-4,1) and Circle's only piece, a Pearl, at
/// (0,-3):
///
/// 1. the Ruby steps to (2,0), the square just beyond the pair, which makes a
///    Launch available (the piece about to be launched has just moved into place);
/// 2. the Launch sends it back through the pair, along the row, to (-1,0),
///    (-2,0), (-3,0) or (-4,0) (four targets, range four), and only at (-3,0)
///    does it stand next to the other Ruby, which makes a Fire available -- along
///    the diagonal through (-2,-1) and (-1,-2) to (0,-3);
/// 3. the Fire takes the Pearl, Circle's last piece: a win by elimination, three
///    actions from the root.
///
/// Nothing else wins: no first step reaches the Pearl or opens a Launch (the Jades'
/// own steps open none, because nothing stands beyond their pair on the new line)
/// and no landing but one makes a pair. The root has 30 actions (seven steps for
/// each Jade, eight for each Ruby), of which exactly one continues. After that
/// step the turn offers four launches and an EndTurn; after the one launch that
/// makes a pair it offers a Fire and an EndTurn; the other three launches end the
/// turn on the spot (no ability follows) and every EndTurn ends it.
#[test]
fn a_turn_can_take_three_actions_and_still_costs_one_level() {
    let (rules, board) = standard();
    let state = positions::three_action_turn(&board);

    let legal = actions(&state, &rules, &board);
    assert_eq!(legal.len(), 30);
    assert!(legal.iter().all(|a| matches!(a, Action::Move { .. })));
    let first = step((3, 0), (2, 0));
    assert!(legal.contains(&first));

    let outcome = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&outcome, &legal);
    assert_eq!(outcome.score, Score::win_in(3));
    assert_eq!(outcome.best_action, Some(first.clone()));
    for (action, value) in &outcome.root_values {
        // Every other first action leaves four pieces against one: +30 (two
        // Jades and two Rubies against the Pearl, ten points a piece).
        let expected = if *action == first {
            Score::win_in(3)
        } else {
            points(30)
        };
        assert_eq!(*value, expected, "{action:?}");
    }
    assert_eq!(
        outcome.counts,
        Counts {
            // 30 first actions, the 5 that follow the step, the 2 that follow the
            // launch that makes a pair.
            atomic_actions: 30 + 5 + 2,
            // 29 steps, an EndTurn, three launches that end the turn, one EndTurn.
            completed_turns: 29 + 1 + 3 + 1,
            terminal_nodes: 1,
            horizon_leaves: 29 + 1 + 3 + 1,
            no_action_nodes: 0,
        }
    );

    // The same turn from the middle of it. After the step the root is in the second
    // stage and offers the four launches (in order of landing square) and an
    // EndTurn: the best is the launch to (-3,0), a win two actions from here.
    let mut after_step = state.clone();
    turn::apply_action(&mut after_step, &rules, &board, Square, first).unwrap();
    let second = actions(&after_step, &rules, &board);
    assert_eq!(second.len(), 5);
    assert!(second[..4]
        .iter()
        .all(|a| matches!(a, Action::Launch { .. })));
    assert_eq!(second[4], Action::EndTurn);
    let from_second = minimax(&after_step, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&from_second, &second);
    assert_eq!(from_second.score, Score::win_in(2));
    assert_eq!(from_second.best_action, Some(second[1].clone()));
    assert_eq!(
        from_second.counts,
        Counts {
            atomic_actions: 5 + 2,
            completed_turns: 1 + 3 + 1,
            terminal_nodes: 1,
            horizon_leaves: 1 + 3 + 1,
            no_action_nodes: 0,
        }
    );

    // And from the last stage: a Fire that wins, and an EndTurn.
    let mut after_launch = after_step.clone();
    turn::apply_action(&mut after_launch, &rules, &board, Square, second[1].clone()).unwrap();
    let third = actions(&after_launch, &rules, &board);
    assert_eq!(third.len(), 2);
    assert!(matches!(third[0], Action::Fire(_)));
    assert_eq!(third[1], Action::EndTurn);
    let from_third = minimax(&after_launch, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&from_third, &third);
    assert_eq!(from_third.score, Score::win_in(1));
    assert_eq!(from_third.best_action, Some(third[0].clone()));
    assert_eq!(
        from_third.counts,
        Counts {
            atomic_actions: 2,
            completed_turns: 1,
            terminal_nodes: 1,
            horizon_leaves: 1,
            no_action_nodes: 0,
        }
    );
}

// ---------------------------------------------------------------------------
// The opponent's reply is a minimum.
// ---------------------------------------------------------------------------

/// Square's Ruby at (0,0) faces a Circle Pearl at (2,0) with a Circle Ruby
/// behind it at (3,0). A piece that arrives next to an enemy eliminates it, so:
///
/// * the Ruby's three steps to (1,-1), (1,0), (1,1) each arrive next to the
///   Pearl and eliminate it, which is worth 0 (one piece against one) against
///   the -10 of every other step, so at depth 1 the first of the three, (1,-1),
///   is the best;
/// * but each of them then loses the Ruby: Circle's remaining Ruby steps to
///   (2,0), next to wherever the Ruby now is, and Square has nothing left -- a
///   loss at distance 2;
/// * the steps to (0,-1) and (0,1) are no better: the Pearl steps next to the
///   Ruby ((1,-1) or (1,0) for the one, (1,0) or (1,1) for the other);
/// * the steps to (-1,-1), (-1,0), (-1,1) are out of reach of anything, so Circle
///   can only shuffle and the value stays at -10 (one piece against two).
///
/// So a search that stopped at depth 1 would walk into the recapture, and one
/// that looks at the reply sees it: the best value at depth 2 is -10, reached
/// first by (-1,-1).
///
/// The counts follow from how many replies Circle has under each of Square's
/// steps and how many of those capture the Ruby. With both its pieces Circle has
/// fourteen replies: the Pearl at (2,0) and the Ruby at (3,0) each have eight
/// neighbours, less the one the other occupies, so seven apiece. After the Pearl
/// is taken the Ruby has all eight of its own. In the order of Square's steps:
///
/// ```text
///   step      replies   of which capture the Ruby
///   (-1,-1)     14      0
///   (-1,0)      14      0
///   (-1,1)      14      0
///   (0,-1)      14      2   the Pearl to (1,-1) or (1,0)
///   (0,1)       14      2   the Pearl to (1,0) or (1,1)
///   (1,-1)       8      2   the Ruby to (2,-1) or (2,0)
///   (1,0)        8      3   the Ruby to (2,-1), (2,0) or (2,1)
///   (1,1)        8      2   the Ruby to (2,0) or (2,1)
/// ```
///
/// A capture ends the game (a terminal, not a completed turn); every other
/// reply ends Circle's turn on a leaf.
#[test]
fn the_opponents_reply_is_a_minimum_and_can_overturn_the_first_look() {
    let (rules, board) = standard();
    let state = positions::recapture(&board);
    let legal = actions(&state, &rules, &board);
    let steps: Vec<Action> = [
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, -1),
        (0, 1),
        (1, -1),
        (1, 0),
        (1, 1),
    ]
    .iter()
    .map(|&to| step((0, 0), to))
    .collect();
    assert_eq!(legal, steps);

    let one = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&one, &legal);
    assert_eq!(one.score, points(0));
    assert_eq!(one.best_action, Some(step((0, 0), (1, -1))));
    let one_values: Vec<Score> = one.root_values.iter().map(|(_, v)| *v).collect();
    assert_eq!(
        one_values,
        [-10, -10, -10, -10, -10, 0, 0, 0].map(points).to_vec()
    );

    let two = minimax(&state, &rules, &board, &PieceCount, 2);
    assert_outcome_is_coherent(&two, &legal);
    assert_eq!(two.score, points(-10));
    assert_eq!(two.best_action, Some(step((0, 0), (-1, -1))));
    let two_values: Vec<Score> = two.root_values.iter().map(|(_, v)| *v).collect();
    assert_eq!(
        two_values,
        vec![
            points(-10),
            points(-10),
            points(-10),
            Score::loss_in(2),
            Score::loss_in(2),
            Score::loss_in(2),
            Score::loss_in(2),
            Score::loss_in(2),
        ]
    );

    // (replies, captures) under each of Square's eight steps: the table above.
    let replies = [
        (14, 0),
        (14, 0),
        (14, 0),
        (14, 2),
        (14, 2),
        (8, 2),
        (8, 3),
        (8, 2),
    ];
    let all_replies: u64 = replies.iter().map(|&(n, _)| n).sum();
    let captures: u64 = replies.iter().map(|&(_, c)| c).sum();
    assert_eq!(
        two.counts,
        Counts {
            atomic_actions: 8 + all_replies,
            completed_turns: 8 + (all_replies - captures),
            terminal_nodes: captures,
            horizon_leaves: all_replies - captures,
            no_action_nodes: 0,
        }
    );
}

// ---------------------------------------------------------------------------
// A root in the middle of a turn.
// ---------------------------------------------------------------------------

/// The two-action position, with the first step already taken: Square's Ruby has
/// moved to (1,1), the turn is in its second stage, and the root's choices are
/// the Fire and an EndTurn. A root like this starts by finishing the turn it is
/// in -- depth 1 is the rest of that turn -- and the distance of the win is
/// counted from the root, so it is 1, not 2.
#[test]
fn a_root_in_the_middle_of_a_turn_finishes_that_turn_first() {
    let (rules, board) = standard();
    let mut state = positions::two_action_turn(&board);
    turn::apply_action(&mut state, &rules, &board, Square, step((1, 0), (1, 1))).unwrap();

    let legal = actions(&state, &rules, &board);
    assert_eq!(legal.len(), 2);
    assert!(matches!(legal[0], Action::Fire(_)));
    assert_eq!(legal[1], Action::EndTurn);

    let outcome = minimax(&state, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&outcome, &legal);
    assert_eq!(outcome.score, Score::win_in(1));
    assert_eq!(outcome.best_action, Some(legal[0].clone()));
    // EndTurn closes the turn on two Rubies against a Pearl.
    assert_eq!(outcome.root_values[1].1, points(10));
    assert_eq!(
        outcome.counts,
        Counts {
            atomic_actions: 2,
            completed_turns: 1,
            terminal_nodes: 1,
            horizon_leaves: 1,
            no_action_nodes: 0,
        }
    );
}

// ---------------------------------------------------------------------------
// No legal action.
// ---------------------------------------------------------------------------

/// A side with nothing to move has no result in the engine's eyes -- nobody has
/// won, nothing was played -- so the reference, like the search, values the
/// position by the evaluator and reports no action. Here Circle is to move with
/// no pieces at all, and the position is judged from Circle's side: one Square
/// piece against none, -10.
#[test]
fn a_root_with_no_legal_action_is_an_evaluation_not_a_result() {
    let (rules, board) = standard();
    let state = build(&board, &[(0, 0, Ruby, Square)], Circle);
    assert!(actions(&state, &rules, &board).is_empty());

    for depth in [1, 2, 3] {
        let outcome = minimax(&state, &rules, &board, &PieceCount, depth);
        assert_outcome_is_coherent(&outcome, &[]);
        assert_eq!(outcome.score, points(-10), "depth {depth}");
        assert_eq!(outcome.best_action, None);
        assert_eq!(
            outcome.counts,
            Counts {
                atomic_actions: 0,
                completed_turns: 0,
                terminal_nodes: 0,
                horizon_leaves: 0,
                no_action_nodes: 1,
            },
            "depth {depth}"
        );
    }
}

/// A Circle Ruby at the tip of the board, (12,0), whose only three neighbours --
/// (11,-1), (11,0), (11,1) -- are occupied, has no step, no ability and no
/// result: Circle, to move, has nothing. Square has three pieces holding it
/// there (a Pearl, a Void and a Ruby, which share no ability) and a fourth, a
/// Void at (-4,0), free to roam.
///
/// Whatever Square does with the free Void leaves Circle with nothing to do, so
/// at depth 2 each of its eight steps ((-5,-1) (-5,0) (-5,1) (-4,-1) (-4,1)
/// (-3,-1) (-3,0) (-3,1)) reaches a no-action node, valued by `PieceCount`: four
/// Square pieces against one, +30. They sort before the blockers' steps, so the
/// first of them is the answer.
///
/// Moving a blocker lets the Ruby out -- into the square it vacated, its only
/// step -- and there it eliminates every Square piece next to it: the blocker
/// that just moved (it stepped to a neighbour of that square) and, because (11,0)
/// is next to both (11,-1) and (11,1), the middle blocker too when an end one
/// moves, or both end ones when the middle one does. That leaves two Square
/// pieces against one, +10, after a Pearl's four steps and a Ruby's four, and one
/// against one, 0, after the Void's three.
///
/// At depth 1 the same nodes are horizon leaves -- the horizon is looked at
/// before the question of whether there is anything to search -- so they are
/// counted as leaves, not as no-action nodes, and every root action is worth the
/// same +30 because Circle has not yet replied.
#[test]
fn a_side_to_move_with_nothing_to_do_mid_tree_is_valued_by_the_evaluator() {
    let (rules, board) = standard();

    // Circle has nothing to do from here, with either side nominally to move.
    let circle_root = positions::stuck_ruby(&board, Circle);
    assert!(actions(&circle_root, &rules, &board).is_empty());
    let root = minimax(&circle_root, &rules, &board, &PieceCount, 2);
    assert_eq!(root.score, points(-30), "one Circle piece against four");
    assert_eq!(root.best_action, None);
    assert_eq!(root.counts.nodes(), 1);
    assert_eq!(root.counts.no_action_nodes, 1);

    let square_root = positions::stuck_ruby(&board, Square);
    let legal = actions(&square_root, &rules, &board);
    let void_steps: Vec<Action> = [
        (-5, -1),
        (-5, 0),
        (-5, 1),
        (-4, -1),
        (-4, 1),
        (-3, -1),
        (-3, 0),
        (-3, 1),
    ]
    .iter()
    .map(|&to| step((-4, 0), to))
    .collect();
    // The Void's eight steps, then the Pearl's four, the middle Void's three and
    // the Ruby's four: every neighbour of a blocker, less the squares held by the
    // other blockers and the Circle Ruby.
    assert_eq!(legal.len(), 8 + 4 + 3 + 4);
    assert_eq!(
        &legal[..8],
        &void_steps[..],
        "the free Void's steps sort before the blockers'"
    );

    let deep = minimax(&square_root, &rules, &board, &PieceCount, 2);
    assert_outcome_is_coherent(&deep, &legal);
    assert_eq!(deep.score, points(30));
    assert_eq!(deep.best_action, Some(void_steps[0].clone()));
    let values: Vec<Score> = deep.root_values.iter().map(|(_, v)| *v).collect();
    let expected: Vec<Score> = [
        30, 30, 30, 30, 30, 30, 30, 30, 10, 10, 10, 10, 0, 0, 0, 10, 10, 10, 10,
    ]
    .iter()
    .map(|&v| points(v))
    .collect();
    assert_eq!(values, expected);
    // Eight no-action nodes (the free Void's steps) and eleven one-reply nodes
    // (each blocker step: the Ruby's one way out), every reply a leaf.
    assert_eq!(
        deep.counts,
        Counts {
            atomic_actions: 19 + 11,
            completed_turns: 19 + 11,
            terminal_nodes: 0,
            horizon_leaves: 11,
            no_action_nodes: 8,
        }
    );

    let shallow = minimax(&square_root, &rules, &board, &PieceCount, 1);
    assert_outcome_is_coherent(&shallow, &legal);
    assert_eq!(shallow.score, points(30));
    assert_eq!(shallow.best_action, Some(void_steps[0].clone()));
    assert!(shallow.root_values.iter().all(|(_, v)| *v == points(30)));
    assert_eq!(
        shallow.counts,
        Counts {
            atomic_actions: 19,
            completed_turns: 19,
            terminal_nodes: 0,
            horizon_leaves: 19,
            no_action_nodes: 0,
        },
        "at depth 1 the turn's end is the horizon, and is counted as one"
    );
}

/// The reference refuses what it cannot value: a position nobody can play from.
/// (A finished game is the case that matters: it has a result and no future.)
#[test]
#[should_panic(expected = "a root must be playing")]
fn the_reference_refuses_a_finished_game() {
    let (rules, board) = standard();
    let mut state = positions::step_onto_goal(&board, Square);
    turn::apply_action(&mut state, &rules, &board, Square, step((0, 5), (0, 6))).unwrap();
    let _ = minimax(&state, &rules, &board, &PieceCount, 1);
}
