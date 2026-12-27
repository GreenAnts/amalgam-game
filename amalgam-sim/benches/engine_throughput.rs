//! Raw engine throughput: `turn::legal_actions` cost alone, and
//! perft-style node counting -- the "legal actions / second" and
//! "nodes / second" figures `AMALGAM_AI_IMPLEMENTATION_PLAN.md` Section
//! 27 calls out as things to track from the start, before any search
//! exists to benchmark. This is the criterion-tracked, statistically
//! sampled counterpart to `amalgam-scenarios/examples/perft.rs`'s
//! one-off `Instant`-based measurements (Section 27 asks for exactly
//! this pairing: keep the example as a quick manual probe, add a real
//! `criterion` benchmark alongside it) -- run with
//! `cargo bench -p amalgam-sim --bench engine_throughput`.
//!
//! The second half measures the search boundary (plan Task 5) against the
//! clone-based path the first half uses, so every pair can be read side by
//! side: `legal_actions_into` (a position enumerating itself into a reused
//! buffer) against `legal_actions`, at each of the three turn stages Section 27
//! asks to have benchmarked separately; `apply` + `undo` against clone +
//! `apply_action`; and perft by apply/undo against perft by clone. The way a
//! search actually moves -- `list_legal_actions` into an `ActionList`, then
//! `apply_listed` by index, which skips the check `apply` makes -- is measured
//! beside `apply` in the same two groups. Every perft walk is checked to agree
//! with the clone-based count before any of them is timed. A third group,
//! `enumeration_components`, splits the cost of one enumeration into its parts
//! (movement, then the five ability queries): Section 22 records what it
//! showed, and the group is the yardstick any later change to those parts has
//! to beat.

use amalgam_engine::{
    turn, Action, ActionList, Board, Coord, GameState, Phase, Piece, PieceKind, Rules,
    SearchPosition, Side, TurnStage,
};
use amalgam_scenarios::load_named;
use criterion::{black_box, criterion_group, criterion_main, Criterion};

/// Same shape as `amalgam-scenarios/examples/perft.rs`'s `perft`: no
/// reimplemented rules, just repeated `turn::legal_actions`/
/// `turn::apply_action` calls. Duplicated here rather than imported --
/// examples aren't reusable library code across crates, and perft-style
/// tree-walking has never needed to be part of `amalgam-scenarios`'
/// public API.
fn perft(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> u64 {
    if depth == 0 || state.phase() != Phase::Playing {
        return 1;
    }
    let side = state.current_side();
    let actions = turn::legal_actions(state, rules, board, side);
    if depth == 1 {
        return actions.len() as u64;
    }
    let mut nodes = 0u64;
    for action in actions {
        let mut next = state.clone();
        if turn::apply_action(&mut next, rules, board, side, action).is_ok() {
            nodes += perft(&next, rules, board, depth - 1);
        }
    }
    nodes
}

fn standard_state(board: &Board, rules: &Rules) -> GameState {
    load_named("standard")
        .expect("built-in standard scenario")
        .to_game_state_with_rules(board, rules)
        .expect("valid standard position")
}

fn legal_actions_from_standard_opening(c: &mut Criterion) {
    let board = Board::standard();
    let rules = Rules::standard();
    let state = standard_state(&board, &rules);
    assert_eq!(state.turn().stage, TurnStage::Start);

    c.bench_function("legal_actions/standard_opening_start_stage", |b| {
        b.iter(|| {
            turn::legal_actions(
                black_box(&state),
                black_box(&rules),
                black_box(&board),
                state.current_side(),
            )
        })
    });
}

fn legal_actions_with_a_fire_pair_standing(c: &mut Criterion) {
    // A position with a ready ability pair has different branching
    // characteristics than a fresh Start position with none -- the AI
    // plan's Section 27 flags benchmarking turn stages separately
    // rather than assuming one number represents the whole game.
    // `fire_basic` offers its Fire option immediately at Start
    // (see `abilities/fire.rs`: at Start, every standing pair with a
    // valid target is offered), so this measures that branching-factor
    // difference without needing a PostPrimary position specifically.
    let board = Board::standard();
    let rules = Rules::standard();
    let state = load_named("fire_basic")
        .expect("built-in fire_basic scenario")
        .to_game_state_with_rules(&board, &rules)
        .expect("valid fire_basic position");

    c.bench_function("legal_actions/fire_basic_pair_standing", |b| {
        b.iter(|| {
            turn::legal_actions(
                black_box(&state),
                black_box(&rules),
                black_box(&board),
                state.current_side(),
            )
        })
    });
}

fn perft_depth_3_from_standard_opening(c: &mut Criterion) {
    // Depth 3: deep enough to walk a real (if small) tree rather than
    // just call legal_actions once, shallow enough that criterion's
    // repeated sampling still finishes quickly. See
    // amalgam-scenarios/examples/perft.rs for a one-off measurement up
    // to depth 4.
    let board = Board::standard();
    let rules = Rules::standard();
    let state = standard_state(&board, &rules);

    c.bench_function("perft/depth_3_from_standard_opening", |b| {
        b.iter(|| perft(black_box(&state), black_box(&rules), black_box(&board), 3))
    });
}

/// The way a search walks: the position enumerates itself into one reused list
/// per ply, and each action is applied and undone -- no clone per node. The same
/// shape as the clone-based `perft` above, so the two counts must agree.
fn perft_search(
    position: &mut SearchPosition<'_>,
    depth: u32,
    lists: &mut Vec<Vec<Action>>,
) -> u64 {
    if depth == 0 || position.phase() != Phase::Playing {
        return 1;
    }
    let ply = position.depth();
    if lists.len() <= ply {
        lists.resize_with(ply + 1, Vec::new);
    }
    let mut actions = std::mem::take(&mut lists[ply]);
    position.legal_actions_into(&mut actions);
    let nodes = if depth == 1 {
        actions.len() as u64
    } else {
        let mut nodes = 0u64;
        for action in &actions {
            let token = position
                .apply(action)
                .expect("an enumerated action applies");
            nodes += perft_search(position, depth - 1, lists);
            position.undo(token);
        }
        nodes
    };
    lists[ply] = actions;
    nodes
}

/// The walk `amalgam-ai`'s search makes: the position lists its actions into a
/// stamped `ActionList` per ply and each one is applied by index with
/// `apply_listed`, which does not check it again. The same tree as
/// `perft_search`, so the two counts must agree.
fn perft_search_listed(
    position: &mut SearchPosition<'_>,
    depth: u32,
    lists: &mut Vec<ActionList>,
) -> u64 {
    if depth == 0 || position.phase() != Phase::Playing {
        return 1;
    }
    let ply = position.depth();
    if lists.len() <= ply {
        lists.resize_with(ply + 1, ActionList::new);
    }
    let mut actions = std::mem::take(&mut lists[ply]);
    position.list_legal_actions(&mut actions);
    let nodes = if depth == 1 {
        actions.len() as u64
    } else {
        let mut nodes = 0u64;
        for index in 0..actions.len() {
            let token = position.apply_listed(&actions, index);
            nodes += perft_search_listed(position, depth - 1, lists);
            position.undo(token);
        }
        nodes
    };
    lists[ply] = actions;
    nodes
}

/// The first position, in the engine's own action order, that one action from
/// `state` reaches with the same side still to move at `TurnStage::PostPrimary`.
/// The standard opening reaches one in a single action, with far fewer legal
/// actions than the opening itself has -- which is why the stages are
/// benchmarked separately rather than averaged.
fn post_primary_state(state: &GameState, rules: &Rules, board: &Board) -> GameState {
    let side = state.current_side();
    for action in turn::legal_actions(state, rules, board, side) {
        let mut next = state.clone();
        turn::apply_action(&mut next, rules, board, side, action).expect("a legal action applies");
        if next.phase() == Phase::Playing
            && next.current_side() == side
            && next.turn().stage == TurnStage::PostPrimary
        {
            return next;
        }
    }
    panic!("no single action from this position reaches PostPrimary");
}

/// A position at `TurnStage::PostLaunch` with a follow-up fire on offer. No
/// built-in scenario reaches one, so this is built here: the same geometry as
/// the engine's own launch-then-fire test position (a Ruby launched to (3, 0)
/// lands beside another Ruby, and the new pair can fire at the Pearl),
/// reconstructed because the engine's test helpers are crate-private.
fn post_launch_state(rules: &Rules, board: &Board) -> GameState {
    let mut state = GameState::from_position(board, std::iter::empty(), Side::Square)
        .expect("an empty position is always valid");
    for (x, y, kind, side) in [
        (0, 0, PieceKind::Jade, Side::Square),
        (1, 0, PieceKind::Jade, Side::Square),
        (-1, 0, PieceKind::Ruby, Side::Square), // the piece that gets launched
        (4, 0, PieceKind::Ruby, Side::Square),  // beside the landing square
        (5, 0, PieceKind::Pearl, Side::Circle), // what the resulting pair fires at
        (0, 6, PieceKind::Amalgam, Side::Circle), // keeps the opponent alive
    ] {
        state.editor_set_piece(Coord::new(x, y), Piece::new(kind, side));
    }
    let launch = turn::legal_actions(&state, rules, board, Side::Square)
        .into_iter()
        .find(|a| {
            matches!(a, Action::Launch { option, target }
                if option.launched_from == Coord::new(-1, 0) && *target == Coord::new(3, 0))
        })
        .expect("the launch to (3, 0) is available");
    turn::apply_action(&mut state, rules, board, Side::Square, launch).expect("a legal launch");
    assert_eq!(state.turn().stage, TurnStage::PostLaunch);
    state
}

fn fire_basic_state(board: &Board, rules: &Rules) -> GameState {
    load_named("fire_basic")
        .expect("built-in fire_basic scenario")
        .to_game_state_with_rules(board, rules)
        .expect("valid fire_basic position")
}

fn legal_actions_at_the_later_turn_stages(c: &mut Criterion) {
    // The client-boundary half of the stage comparison for the two stages the
    // benchmarks above do not cover; the Start-stage pair is already there.
    let board = Board::standard();
    let rules = Rules::standard();
    let post_primary = post_primary_state(&standard_state(&board, &rules), &rules, &board);
    let post_launch = post_launch_state(&rules, &board);

    for (label, state) in [
        ("post_primary_stage", post_primary),
        ("post_launch_stage", post_launch),
    ] {
        c.bench_function(&format!("legal_actions/{label}"), |b| {
            b.iter(|| {
                turn::legal_actions(
                    black_box(&state),
                    black_box(&rules),
                    black_box(&board),
                    state.current_side(),
                )
            })
        });
    }
}

fn legal_actions_into_at_each_turn_stage(c: &mut Criterion) {
    // The search boundary: the position enumerates itself, with no copy, into a
    // buffer that is kept from call to call -- the steady state of a search
    // holding one buffer per ply. Same positions, same labels as the
    // `legal_actions/...` benchmarks, so each pair reads side by side.
    let board = Board::standard();
    let rules = Rules::standard();
    let standard = standard_state(&board, &rules);
    let post_primary = post_primary_state(&standard, &rules, &board);
    let post_launch = post_launch_state(&rules, &board);

    for (label, state) in [
        ("standard_opening_start_stage", standard),
        ("fire_basic_pair_standing", fire_basic_state(&board, &rules)),
        ("post_primary_stage", post_primary),
        ("post_launch_stage", post_launch),
    ] {
        let position = SearchPosition::new(&state, &rules, &board).expect("a Playing position");
        let mut actions = Vec::new();
        c.bench_function(&format!("legal_actions_into/{label}"), |b| {
            b.iter(|| {
                black_box(&position).legal_actions_into(&mut actions);
                black_box(actions.len())
            })
        });

        // What a search had to do before the pathway existed: copy the position
        // out as a `GameState` at every node, then ask the clients' function.
        // The difference from the benchmark above is what skipping that copy
        // (and the fresh list) buys at this position's size.
        c.bench_function(&format!("legal_actions_via_state_copy/{label}"), |b| {
            b.iter(|| {
                let copy = black_box(&position).to_game_state();
                turn::legal_actions(&copy, &rules, &board, position.side_to_move())
            })
        });
    }
}

fn enumeration_components_at_the_standard_opening(c: &mut Criterion) {
    // Where one enumeration's time goes, using only the engine's public
    // queries. `legal_actions` is the movement part plus the five ability
    // queries plus a final sort; the first benchmark below contains the
    // second, so the two read as "all of movement" and "of which: working out
    // each piece's destinations".
    let board = Board::standard();
    let rules = Rules::standard();
    let state = standard_state(&board, &rules);
    let side = state.current_side();
    let own: Vec<Coord> = state
        .pieces()
        .iter()
        .filter(|(_, piece)| piece.side == side)
        .map(|(&coord, _)| coord)
        .collect();

    c.bench_function(
        "enumeration_components/available_moves_standard_opening",
        |b| b.iter(|| turn::available_moves(black_box(&state), &rules, &board, side)),
    );
    c.bench_function(
        "enumeration_components/legal_destinations_every_own_piece_standard_opening",
        |b| {
            b.iter(|| {
                for &from in &own {
                    black_box(amalgam_engine::legal_destinations(
                        black_box(&state),
                        &rules,
                        &board,
                        from,
                    ));
                }
            })
        },
    );
    c.bench_function(
        "enumeration_components/ability_queries_standard_opening",
        |b| {
            b.iter(|| {
                let state = black_box(&state);
                (
                    turn::available_swaps(state, &rules, &board, side),
                    turn::available_launches(state, &rules, &board, side),
                    turn::available_fires(state, &rules, &board, side),
                    turn::available_waves(state, &rules, &board, side),
                    turn::available_saps(state, &rules, &board, side),
                )
            })
        },
    );
}

fn transition_from_standard_opening(c: &mut Criterion) {
    // One plain move from the opening, two ways: what perft above does at every
    // node (clone the state, apply to the copy) against the search position's
    // apply and the undo that takes it back. Both include the engine's own
    // end-of-action work, so the pair compares like with like. One caveat runs
    // against the search side: a scenario-loaded state has an empty history,
    // while a state deep into a played game carries all of it and `clone`
    // copies it, so this pair understates what apply/undo saves over cloning
    // a played game's state.
    let board = Board::standard();
    let rules = Rules::standard();
    let state = standard_state(&board, &rules);
    let side = state.current_side();
    let action = turn::legal_actions(&state, &rules, &board, side)
        .into_iter()
        .next()
        .expect("the opening has a move");

    c.bench_function("transition/clone_and_apply_action_standard_opening", |b| {
        b.iter(|| {
            let mut next = black_box(&state).clone();
            turn::apply_action(
                &mut next,
                black_box(&rules),
                black_box(&board),
                side,
                action.clone(),
            )
            .expect("a legal action applies");
            next
        })
    });

    let mut position = SearchPosition::new(&state, &rules, &board).expect("a Playing position");
    c.bench_function("transition/apply_and_undo_standard_opening", |b| {
        b.iter(|| {
            let token = position
                .apply(black_box(&action))
                .expect("a legal action applies");
            position.undo(token);
        })
    });

    // The same action through the door a search uses. The list is made once,
    // outside the loop, as a search makes it once per node and applies many
    // actions from it; the position is back in the state it was listed in after
    // every undo, so the same list is good for every iteration. The difference
    // from the benchmark above is what skipping the option check buys.
    let mut list = ActionList::new();
    position.list_legal_actions(&mut list);
    assert_eq!(list[0], action, "index 0 is the action applied above");
    c.bench_function("transition/apply_listed_and_undo_standard_opening", |b| {
        b.iter(|| {
            let token = position.apply_listed(black_box(&list), 0);
            position.undo(token);
        })
    });
}

fn perft_search_depth_3_from_standard_opening(c: &mut Criterion) {
    // The standing node-count benchmark for the search path (plan Task 5):
    // the same tree as `perft/depth_3_from_standard_opening`, walked by
    // apply/undo with a reused list per ply instead of a clone per node.
    let board = Board::standard();
    let rules = Rules::standard();
    let state = standard_state(&board, &rules);
    let mut position = SearchPosition::new(&state, &rules, &board).expect("a Playing position");
    let mut lists = Vec::new();

    let mut listed = Vec::new();

    // Every walk must count the same tree before any is timed.
    let expected = perft(&state, &rules, &board, 3);
    assert_eq!(
        perft_search(&mut position, 3, &mut lists),
        expected,
        "apply/undo and clone-based perft disagree"
    );
    assert_eq!(
        perft_search_listed(&mut position, 3, &mut listed),
        expected,
        "apply_listed/undo and clone-based perft disagree"
    );

    c.bench_function("perft/depth_3_from_standard_opening_search_position", |b| {
        b.iter(|| perft_search(black_box(&mut position), 3, black_box(&mut lists)))
    });
    c.bench_function(
        "perft/depth_3_from_standard_opening_search_position_listed",
        |b| b.iter(|| perft_search_listed(black_box(&mut position), 3, black_box(&mut listed))),
    );
}

criterion_group!(
    benches,
    legal_actions_from_standard_opening,
    legal_actions_with_a_fire_pair_standing,
    perft_depth_3_from_standard_opening,
    legal_actions_at_the_later_turn_stages,
    legal_actions_into_at_each_turn_stage,
    enumeration_components_at_the_standard_opening,
    transition_from_standard_opening,
    perft_search_depth_3_from_standard_opening
);
criterion_main!(benches);
