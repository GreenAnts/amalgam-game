//! The search boundary's enumeration against the clients': one list, at every
//! node a search could reach.
//!
//! `SearchPosition::legal_actions_into` and `turn::legal_actions` run one
//! implementation, so comparing the two with each other alone would prove
//! little. What can go wrong is everything around that implementation:
//! reading the wrong field, a buffer that leaks the last node's actions, an
//! undo that leaves the position enumerating differently from before it, and,
//! one day, someone making the core itself faster. So every check here has an
//! independent reference:
//!
//! * the authoritative state -- a clone driven only by `apply_action`, which
//!   never touches the journal or an undo -- enumerated by the clients' own
//!   `legal_actions`;
//! * [`by_category`], the answer assembled the long way from the `available_*`
//!   queries, in a different order and with a different sort.
//!
//! Like the other search-side tests, the walks assert their own coverage, so a
//! corpus that quietly stops reaching a case fails instead of passing
//! vacuously.

use std::collections::BTreeSet;

use super::*;
use crate::abilities::fire::{fire_options, FireOption};
use crate::abilities::launch::{launch_options, LaunchOption};
use crate::abilities::sap::{sap_options, SapOption};
use crate::abilities::swap::SwapOption;
use crate::abilities::wave::{wave_options, WaveOption};
use crate::test_support::{
    assert_pieces_coherent, kind_name, launch_then_fire_position, pick_ability_biased,
    random_position, swap_then_fire_position, the_fire, the_launch, Rng,
};
use crate::turn::{
    apply_action, available_fires, available_launches, available_moves, available_saps,
    available_swaps, available_waves, legal_actions,
};

fn fixtures() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

/// What the buffer-storage tests reserve: far more than any list in them
/// holds, and not a size a `Vec` grown from empty by pushing ever has (those
/// are 4, 8, 16, ...), so a buffer that still has it was never regrown.
const RESERVED: usize = 1_000;

/// The complete enumeration the way a client must *not* build it -- ask each
/// category on its own and union the answers by hand -- kept here as the
/// simple reference the single implementation behind `legal_actions` has to
/// equal. Deliberately assembled in another order, and with a stable sort,
/// from the implementation it checks.
fn by_category(state: &GameState, rules: &Rules, board: &Board, side: Side) -> Vec<Action> {
    let mut actions = Vec::new();
    if state.phase() != Phase::Playing || state.current_side() != side {
        return actions;
    }
    if state.turn().stage != TurnStage::Start {
        actions.push(Action::EndTurn);
    }
    for option in available_launches(state, rules, board, side) {
        for &target in &option.targets {
            actions.push(Action::Launch {
                option: option.clone(),
                target,
            });
        }
    }
    actions.extend(
        available_saps(state, rules, board, side)
            .into_iter()
            .map(Action::Sap),
    );
    actions.extend(
        available_waves(state, rules, board, side)
            .into_iter()
            .map(Action::Wave),
    );
    actions.extend(
        available_fires(state, rules, board, side)
            .into_iter()
            .map(Action::Fire),
    );
    actions.extend(
        available_swaps(state, rules, board, side)
            .into_iter()
            .map(Action::Swap),
    );
    actions.extend(
        available_moves(state, rules, board, side)
            .into_iter()
            .map(|(from, to)| Action::Move { from, to }),
    );
    actions.sort();
    actions
}

/// Where each kind of action sorts, written out so that reordering `Action`'s
/// variants -- which would silently reorder every enumeration and every
/// "first legal action" tie-break built on it -- fails a test instead. No
/// wildcard arm: a new variant has to be placed on purpose.
fn kind_rank(action: &Action) -> u8 {
    match action {
        Action::Move { .. } => 0,
        Action::Swap(_) => 1,
        Action::Launch { .. } => 2,
        Action::Fire(_) => 3,
        Action::Wave(_) => 4,
        Action::Sap(_) => 5,
        Action::EndTurn => 6,
    }
}

fn stage_name(stage: TurnStage) -> &'static str {
    match stage {
        TurnStage::Start => "Start",
        TurnStage::PostPrimary => "PostPrimary",
        TurnStage::PostLaunch => "PostLaunch",
    }
}

/// What a walk reached, so the corpus can be held to account.
#[derive(Default)]
struct Seen {
    nodes: u64,
    /// Kinds of action that appeared in some enumerated list.
    kinds: BTreeSet<&'static str>,
    /// Turn stages at enumerated `Playing` nodes.
    stages: BTreeSet<&'static str>,
    /// Enumerated nodes where the game was already over.
    finished_nodes: u64,
    /// `Playing` nodes whose turn context holds two moved coordinates (after a
    /// swap) *and* that offer an ability follow-up: the merge of two moved
    /// coordinates' options is what is being exercised.
    two_moved_with_follow_up: u64,
    /// Lists containing a Launch option with at least two targets, so the
    /// one-action-per-target expansion is more than a single case.
    wide_launch_nodes: u64,
    /// Re-enumerations after an undo that were compared with the original.
    undo_checks: u64,
}

impl Seen {
    fn assert_exercised(&self) {
        for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
            assert!(
                self.kinds.contains(kind),
                "no enumerated list ever held a {kind}: {:?}",
                self.kinds
            );
        }
        for stage in ["Start", "PostPrimary", "PostLaunch"] {
            assert!(
                self.stages.contains(stage),
                "no node was ever enumerated at turn stage {stage}: {:?}",
                self.stages
            );
        }
        assert!(self.finished_nodes > 0, "no finished game was enumerated");
        assert!(
            self.two_moved_with_follow_up > 0,
            "no node with two moved coordinates and an ability follow-up"
        );
        assert!(
            self.wide_launch_nodes > 0,
            "no Launch option with 2+ targets"
        );
        assert!(
            self.undo_checks > 500,
            "only {} undo checks",
            self.undo_checks
        );
        assert!(self.nodes > 1_000, "only {} nodes", self.nodes);
    }
}

/// A depth-first walk that enumerates the way a search would -- one list per
/// ply, reused for every node at that ply -- and compares every list with the
/// references.
struct Walk<'a> {
    rules: &'a Rules,
    board: &'a Board,
    rng: Rng,
    /// How many children each node descends into; `None` is every child.
    fanout: Option<usize>,
    /// One list per ply. Taken out while its node is explored and put back
    /// afterwards, the way a search that owns its buffers has to.
    lists: Vec<Vec<Action>>,
    /// Scratch for re-enumerating a node after one of its children is undone.
    again: Vec<Action>,
    seen: Seen,
}

impl<'a> Walk<'a> {
    fn new(rules: &'a Rules, board: &'a Board, seed: u64, fanout: Option<usize>) -> Self {
        Walk {
            rules,
            board,
            rng: Rng::new(seed),
            fanout,
            lists: Vec::new(),
            again: Vec::new(),
            seen: Seen::default(),
        }
    }

    /// Walk from `root`, which must be a `Playing` position.
    fn from(&mut self, root: &GameState, depth: u32) {
        let mut pos = SearchPosition::new(root, self.rules, self.board).expect("a Playing root");
        self.node(&mut pos, root, depth);
        assert_eq!(pos.depth(), 0, "the walk must end where it began");
        assert_eq!(
            &pos.to_game_state(),
            root,
            "the walk must end where it began"
        );
    }

    fn node(&mut self, pos: &mut SearchPosition<'_>, reference: &GameState, depth_left: u32) {
        let ply = pos.depth();
        if self.lists.len() <= ply {
            self.lists.resize_with(ply + 1, Vec::new);
        }
        let mut actions = std::mem::take(&mut self.lists[ply]);
        self.fill_and_check(pos, reference, &mut actions);

        if depth_left > 0 && pos.phase() == Phase::Playing {
            for i in self.children(&actions) {
                let side = pos.side_to_move();
                let mut expected = reference.clone();
                apply_action(
                    &mut expected,
                    self.rules,
                    self.board,
                    side,
                    actions[i].clone(),
                )
                .unwrap_or_else(|e| panic!("the reference rejected {:?}: {e:?}", actions[i]));
                let token = pos
                    .apply(&actions[i])
                    .unwrap_or_else(|e| panic!("apply rejected {:?}: {e:?}", actions[i]));

                self.node(pos, &expected, depth_left - 1);

                pos.undo(token);
                assert_pieces_coherent(&pos.state, "after taking a child back");
                // Taking a child back must bring back the enumeration it was
                // chosen from, not merely the pieces.
                pos.legal_actions_into(&mut self.again);
                assert_eq!(
                    self.again, actions,
                    "after undoing {:?} the node enumerates differently from before it",
                    actions[i]
                );
                self.seen.undo_checks += 1;
            }
        }
        self.lists[ply] = actions;
    }

    /// The children to descend into, as indices into `actions`: all of them, or
    /// a seeded sample biased towards the abilities (plain moves would
    /// otherwise crowd out the multi-stage turns).
    fn children(&mut self, actions: &[Action]) -> Vec<usize> {
        match self.fanout {
            None => (0..actions.len()).collect(),
            Some(fanout) => {
                let mut chosen = BTreeSet::new();
                for _ in 0..fanout.min(actions.len()) {
                    let picked = pick_ability_biased(actions, &mut self.rng);
                    chosen.insert(
                        actions
                            .iter()
                            .position(|a| a == picked)
                            .expect("picked from this very list"),
                    );
                }
                chosen.into_iter().collect()
            }
        }
    }

    fn fill_and_check(
        &mut self,
        pos: &SearchPosition<'_>,
        reference: &GameState,
        actions: &mut Vec<Action>,
    ) {
        let (rules, board) = (self.rules, self.board);
        let side = pos.side_to_move();
        let before = pos.to_game_state();
        let (key, depth, stage) = (pos.key(), pos.depth(), pos.turn_stage());
        let context = format!(
            "depth {depth}, stage {}, hash {:016x}",
            stage_name(stage),
            before.position_hash()
        );

        // `actions` still holds whatever the previous node at this ply left in
        // it. Filling it must replace that, not add to it.
        pos.legal_actions_into(actions);

        // Enumerating reads the position and changes nothing.
        assert_eq!(
            pos.to_game_state(),
            before,
            "{context}: enumerating changed the position"
        );
        assert_eq!(pos.key(), key, "{context}: enumerating changed the key");
        assert_eq!(
            pos.depth(),
            depth,
            "{context}: enumerating changed the depth"
        );

        // The same list the clients get -- for a copy of this very position,
        // and for the authoritative state this position is supposed to equal.
        assert_eq!(
            *actions,
            legal_actions(&before, rules, board, side),
            "{context}: differs from legal_actions on a copy of this position"
        );
        assert_eq!(
            *actions,
            legal_actions(reference, rules, board, reference.current_side()),
            "{context}: differs from legal_actions on the authoritative state"
        );
        assert_eq!(
            *actions,
            by_category(&before, rules, board, side),
            "{context}: differs from the by-category reference"
        );

        // Canonical order: sorted, no duplicates, kinds in the documented order.
        for pair in actions.windows(2) {
            assert!(
                pair[0] < pair[1],
                "{context}: not strictly ascending: {:?} then {:?}",
                pair[0],
                pair[1]
            );
            assert!(
                kind_rank(&pair[0]) <= kind_rank(&pair[1]),
                "{context}: kinds out of the documented order: {:?} then {:?}",
                pair[0],
                pair[1]
            );
        }

        // What `TurnStage` says each stage allows, checked independently of the
        // code that enumerates it.
        for action in actions.iter() {
            match action {
                Action::Move { .. } | Action::Swap(_) => assert_eq!(
                    stage,
                    TurnStage::Start,
                    "{context}: a turn-opening action offered mid-turn"
                ),
                Action::Launch { .. } => assert_ne!(
                    stage,
                    TurnStage::PostLaunch,
                    "{context}: a second launch offered in one turn"
                ),
                Action::Fire(_) | Action::Wave(_) | Action::Sap(_) => {}
                Action::EndTurn => assert_ne!(
                    stage,
                    TurnStage::Start,
                    "{context}: EndTurn offered before anything was done"
                ),
            }
        }
        let playing = pos.phase() == Phase::Playing;
        if playing {
            assert_eq!(
                actions.contains(&Action::EndTurn),
                stage != TurnStage::Start,
                "{context}: EndTurn is offered exactly once a turn has begun"
            );
        } else {
            assert!(
                actions.is_empty(),
                "{context}: a finished game offers nothing"
            );
            self.seen.finished_nodes += 1;
        }

        // Coverage.
        self.seen.nodes += 1;
        for action in actions.iter() {
            self.seen.kinds.insert(kind_name(action));
        }
        if playing {
            self.seen.stages.insert(stage_name(stage));
            let follow_up = actions.iter().any(|a| {
                matches!(
                    a,
                    Action::Launch { .. } | Action::Fire(_) | Action::Wave(_) | Action::Sap(_)
                )
            });
            if pos.moved().len() == 2 && follow_up {
                self.seen.two_moved_with_follow_up += 1;
            }
        }
        if actions
            .iter()
            .any(|a| matches!(a, Action::Launch { option, .. } if option.targets.len() >= 2))
        {
            self.seen.wide_launch_nodes += 1;
        }
    }
}

#[test]
fn the_buffer_is_replaced_not_appended_and_its_storage_is_reused() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let position = SearchPosition::new(&root, &rules, &board).unwrap();
    let expected = legal_actions(&root, &rules, &board, Side::Square);
    assert!(
        !expected.contains(&Action::EndTurn),
        "EndTurn is illegal at the start of a turn, so it can only get into the buffer by leaking"
    );

    // The storage is reserved up front, well past what any list here needs,
    // and its address and size are taken *before* the first fill. Comparing a
    // second fill with the first would prove little: an implementation that
    // dropped the buffer and regrew it on every call would regrow to the same
    // size, and an allocator will often hand back the same block. A buffer
    // that was never regrown is the only way to still hold this capacity,
    // which growing from empty -- 4, 8, 16, ... -- cannot reach.
    let mut buffer = Vec::with_capacity(RESERVED);
    buffer.extend([Action::EndTurn, Action::EndTurn, Action::EndTurn]);
    let (pointer, capacity) = (buffer.as_ptr(), buffer.capacity());
    assert!(capacity >= RESERVED && capacity > expected.len());

    // Whatever the buffer held is gone, and the answer is in the same storage.
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, expected);
    assert_eq!(
        (buffer.as_ptr(), buffer.capacity()),
        (pointer, capacity),
        "filling a big enough buffer must use its storage, not replace it"
    );

    // Asking again for the same position gives the same list in the same
    // storage: nothing is appended, and the buffer is refilled in place.
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, expected);
    assert_eq!(
        (buffer.as_ptr(), buffer.capacity()),
        (pointer, capacity),
        "refilling a big enough buffer must reuse its storage"
    );
}

/// A question with no answer still empties the buffer and still leaves its
/// storage alone. There are two such questions -- a finished game, and the
/// side that is not on move -- and both return before anything is pushed, so
/// each is a place a stale list or a replaced buffer could slip through.
#[test]
fn a_question_with_no_answer_empties_the_buffer_and_keeps_its_storage() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, false);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let expected = legal_actions(&root, &rules, &board, Side::Square);

    let mut buffer: Vec<Action> = Vec::with_capacity(RESERVED);
    let (pointer, capacity) = (buffer.as_ptr(), buffer.capacity());
    let storage_kept =
        |buffer: &Vec<Action>| (buffer.as_ptr(), buffer.capacity()) == (pointer, capacity);

    // The side that is not on move. Circle has moves of its own here, so it is
    // the turn check -- and not an empty army -- that leaves it nothing.
    assert!(!available_moves(&root, &rules, &board, Side::Circle).is_empty());
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, expected);
    legal_actions_core(&root, &rules, &board, Side::Circle, &mut buffer);
    assert!(buffer.is_empty(), "the side not on move is offered nothing");
    assert!(
        storage_kept(&buffer),
        "an empty answer must keep the storage"
    );
    assert!(legal_actions(&root, &rules, &board, Side::Circle).is_empty());

    // A finished game, reached by the two-step turn that wins it.
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, expected);
    let launched = position.apply(&the_launch(&root, &rules, &board)).unwrap();
    let fire = the_fire(&position.to_game_state(), &rules, &board);
    let fired = position.apply(&fire).unwrap();
    assert_eq!(position.phase(), Phase::GameOver);
    position.legal_actions_into(&mut buffer);
    assert!(buffer.is_empty(), "a finished game offers nothing");
    assert!(
        storage_kept(&buffer),
        "an empty answer must keep the storage"
    );

    // And the buffer is as good as new afterwards.
    position.undo(fired);
    position.undo(launched);
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, expected);
    assert!(storage_kept(&buffer));
}

/// The order of the *kinds* is part of the canonical order: Move, Swap,
/// Launch, Fire, Wave, Sap, EndTurn. It is checked on one action of each kind
/// rather than on enumerated lists, because no reachable list holds every kind
/// (EndTurn needs a turn begun, Move and Swap need it not begun) and a corpus
/// can go a long time without any list holding some particular pair of kinds --
/// the walks' own rank check would then pass without ever being able to fail.
#[test]
fn the_kinds_of_action_sort_in_the_documented_order() {
    let (origin, east) = (Coord::new(0, 0), Coord::new(1, 0));
    let (pair, direction) = ((origin, east), (1, 0));
    let mut actions = [
        Action::EndTurn,
        Action::Sap(SapOption {
            pair,
            amplified: false,
            targets: vec![east],
        }),
        Action::Wave(WaveOption {
            pair,
            direction,
            amplified: false,
            targets: vec![east],
        }),
        Action::Fire(FireOption {
            pair,
            direction,
            amplified: false,
            target: east,
        }),
        Action::Launch {
            option: LaunchOption {
                pair,
                launched_from: origin,
                direction,
                amplified: false,
                targets: vec![east],
            },
            target: east,
        },
        Action::Swap(SwapOption {
            initiator: origin,
            partner: east,
        }),
        Action::Move {
            from: origin,
            to: east,
        },
    ];
    actions.sort();
    let kinds: Vec<&str> = actions.iter().map(kind_name).collect();
    assert_eq!(
        kinds,
        ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"],
        "the canonical order of action kinds changed; every enumeration and every \
         first-legal-action tie-break changes with it"
    );
    let ranks: Vec<u8> = actions.iter().map(kind_rank).collect();
    assert_eq!(ranks, [0, 1, 2, 3, 4, 5, 6]);
}

#[test]
fn a_finished_game_offers_nothing_and_undoing_the_win_reopens_it() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, false);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut buffer = Vec::new();

    let launch = the_launch(&root, &rules, &board);
    let launched = position.apply(&launch).unwrap();
    position.legal_actions_into(&mut buffer);
    let before_the_win = buffer.clone();
    assert!(
        before_the_win.iter().any(|a| matches!(a, Action::Fire(_))),
        "the launch must leave the winning fire on offer"
    );

    let fire = the_fire(&position.to_game_state(), &rules, &board);
    let fired = position.apply(&fire).unwrap();
    assert_eq!(position.phase(), Phase::GameOver);

    // The buffer is still full from the node before the win. An empty answer
    // has to empty it, not leave that node's actions behind.
    assert!(!buffer.is_empty());
    position.legal_actions_into(&mut buffer);
    assert!(buffer.is_empty(), "a finished game offers nothing");

    position.undo(fired);
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, before_the_win, "undoing the win reopens the game");

    position.undo(launched);
    position.legal_actions_into(&mut buffer);
    assert_eq!(buffer, legal_actions(&root, &rules, &board, Side::Square));
}

/// "Deterministic action order" has to mean the *position's* order, not the
/// hasher's. `state.pieces` is a `HashMap` with a fresh random hasher per
/// instance, so rebuilding a position from its pieces -- in a different
/// insertion order each time -- gives a map that iterates differently. The
/// enumeration must not notice.
#[test]
fn enumeration_order_does_not_depend_on_hasher_state_or_insertion_order() {
    let (rules, board) = fixtures();
    let mut rng = Rng::new(0x0E40_0002);
    let mut compared = 0;
    for _ in 0..30 {
        let root = random_position(&mut rng, &board);
        let reference = legal_actions(&root, &rules, &board, root.current_side());
        assert!(!reference.is_empty());

        let mut pieces: Vec<(Coord, Piece)> = root.pieces().iter().map(|(&c, &p)| (c, p)).collect();
        for _ in 0..6 {
            // Shuffle in place (Fisher-Yates) with the test's own generator.
            for i in (1..pieces.len()).rev() {
                pieces.swap(i, rng.below(i + 1));
            }
            let rebuilt = GameState::from_position(&board, pieces.clone(), root.current_side())
                .expect("the same pieces on the same board");
            let position = SearchPosition::new(&rebuilt, &rules, &board).unwrap();
            let mut buffer = Vec::new();
            position.legal_actions_into(&mut buffer);
            assert_eq!(
                buffer, reference,
                "same position, different insertion order"
            );
            compared += 1;
        }
    }
    assert_eq!(compared, 180);
}

#[test]
fn the_search_boundary_enumerates_what_the_clients_do_at_every_node_of_a_tree_walk() {
    let (rules, board) = fixtures();

    // Hand-authored positions, walked exhaustively: they reach the multi-stage
    // turns (launch then fire, swap then fire, a win) that a sampled walk
    // through random clusters would have to be lucky to find.
    let mut exhaustive = Walk::new(&rules, &board, 0, None);
    for root in [
        launch_then_fire_position(&board, true),
        launch_then_fire_position(&board, false),
        swap_then_fire_position(&board),
    ] {
        exhaustive.from(&root, 2);
    }
    // These positions exist to reach particular cases on purpose. If one stops
    // doing so, that must fail here, not be papered over by a random cluster
    // that happens to wander into the same case below.
    assert!(
        exhaustive.seen.stages.contains("PostLaunch"),
        "launch-then-fire no longer reaches PostLaunch"
    );
    assert!(
        exhaustive.seen.finished_nodes > 0,
        "launch-then-fire (opponent without a spare piece) no longer reaches a win"
    );
    assert!(
        exhaustive.seen.two_moved_with_follow_up > 0,
        "swap-then-fire no longer reaches two moved coordinates with a follow-up"
    );

    // Dense random clusters, sampled with a bias towards the abilities.
    let mut sampled = Walk::new(&rules, &board, 0x0E40_0003, Some(4));
    let mut rng = Rng::new(0x0E40_0004);
    for _ in 0..40 {
        sampled.from(&random_position(&mut rng, &board), 3);
    }

    // Both walks are held to the same account; only together do they reach it
    // all, so merge before checking.
    let (a, b) = (exhaustive.seen, sampled.seen);
    let merged = Seen {
        nodes: a.nodes + b.nodes,
        kinds: a.kinds.union(&b.kinds).copied().collect(),
        stages: a.stages.union(&b.stages).copied().collect(),
        finished_nodes: a.finished_nodes + b.finished_nodes,
        two_moved_with_follow_up: a.two_moved_with_follow_up + b.two_moved_with_follow_up,
        wide_launch_nodes: a.wide_launch_nodes + b.wide_launch_nodes,
        undo_checks: a.undo_checks + b.undo_checks,
    };
    eprintln!(
        "nodes={} kinds={:?} stages={:?} finished={} two_moved_with_follow_up={} wide_launch={} undo_checks={}",
        merged.nodes,
        merged.kinds,
        merged.stages,
        merged.finished_nodes,
        merged.two_moved_with_follow_up,
        merged.wide_launch_nodes,
        merged.undo_checks
    );
    merged.assert_exercised();
}

/// Whole games rather than a tree: random playouts, enumerating at every ply
/// through one reused buffer, then unwinding every apply and checking that
/// each position enumerates exactly as it did on the way down.
#[test]
fn deep_playouts_enumerate_like_the_reference_and_unwind_to_the_same_lists() {
    let (rules, board) = fixtures();
    let mut rng = Rng::new(0x0E40_0005);
    let mut deepest = 0;
    let mut buffer = Vec::new();
    for _ in 0..60 {
        let root = random_position(&mut rng, &board);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut reference = root.clone();
        let mut tokens = Vec::new();
        let mut on_the_way_down: Vec<Vec<Action>> = Vec::new();

        loop {
            position.legal_actions_into(&mut buffer);
            let side = position.side_to_move();
            assert_eq!(
                buffer,
                legal_actions(&reference, &rules, &board, reference.current_side()),
                "ply {}: differs from the authoritative state",
                tokens.len()
            );
            assert_eq!(
                buffer,
                by_category(&reference, &rules, &board, reference.current_side()),
                "ply {}: differs from the by-category reference",
                tokens.len()
            );
            on_the_way_down.push(buffer.clone());
            if buffer.is_empty() || tokens.len() == 60 {
                break;
            }
            let action = pick_ability_biased(&buffer, &mut rng).clone();
            apply_action(&mut reference, &rules, &board, side, action.clone()).unwrap();
            tokens.push(position.apply(&action).unwrap());
        }
        deepest = deepest.max(tokens.len());

        while let Some(token) = tokens.pop() {
            on_the_way_down.pop();
            position.undo(token);
            assert_pieces_coherent(&position.state, "unwinding a playout");
            position.legal_actions_into(&mut buffer);
            assert_eq!(
                &buffer,
                on_the_way_down.last().unwrap(),
                "unwinding to depth {} must restore the enumeration",
                tokens.len()
            );
        }
        assert_eq!(on_the_way_down.len(), 1);
        assert_eq!(position.to_game_state(), root);
    }
    assert!(
        deepest >= 30,
        "the playouts never got deep (deepest: {deepest})"
    );
}

/// The ability enumerators are asked about each coordinate a turn has moved,
/// and the answers are merged so that an option relevant to both is offered
/// once. No rule produces such a turn today: a swap moves two coordinates, one
/// of which ends up holding a Portal, and a Portal belongs to no ability pair,
/// so a swap never makes one option relevant to both. The merge is written to
/// stay correct if that changes -- and nothing else would notice it going
/// wrong, because the turn that needs it cannot be reached by play. So this
/// builds the turn the rules cannot: every pair that has an option marks *both*
/// of its members as moved, which makes each of its options relevant twice.
#[test]
fn an_option_relevant_to_both_moved_coordinates_is_offered_once() {
    let (rules, board) = fixtures();
    let mut rng = Rng::new(0x0E40_0004);
    // Options found under both members of a pair, per ability: exactly the
    // cases the merge has to collapse. Each ability has to reach some, or this
    // checks nothing about it.
    let mut shared = [0usize; 4];
    for _ in 0..150 {
        let mut state = random_position(&mut rng, &board);
        let side = state.current_side();
        let mut pairs: Vec<(Coord, Coord)> = Vec::new();
        pairs.extend(
            available_fires(&state, &rules, &board, side)
                .iter()
                .map(|o| o.pair),
        );
        pairs.extend(
            available_waves(&state, &rules, &board, side)
                .iter()
                .map(|o| o.pair),
        );
        pairs.extend(
            available_saps(&state, &rules, &board, side)
                .iter()
                .map(|o| o.pair),
        );
        pairs.extend(
            available_launches(&state, &rules, &board, side)
                .iter()
                .map(|o| o.pair),
        );
        pairs.sort_unstable();
        pairs.dedup();

        for (a, b) in pairs {
            state.turn.stage = TurnStage::PostPrimary;
            state.turn.moved = vec![a, b];

            let (under_a, under_b) = (
                fire_options(&state, &rules, &board, side, Some(a)),
                fire_options(&state, &rules, &board, side, Some(b)),
            );
            shared[0] += under_a.iter().filter(|o| under_b.contains(o)).count();
            let (under_a, under_b) = (
                wave_options(&state, &rules, &board, side, Some(a)),
                wave_options(&state, &rules, &board, side, Some(b)),
            );
            shared[1] += under_a.iter().filter(|o| under_b.contains(o)).count();
            let (under_a, under_b) = (
                sap_options(&state, &rules, &board, side, Some(a)),
                sap_options(&state, &rules, &board, side, Some(b)),
            );
            shared[2] += under_a.iter().filter(|o| under_b.contains(o)).count();
            let (under_a, under_b) = (
                launch_options(&state, &rules, &board, side, Some(a)),
                launch_options(&state, &rules, &board, side, Some(b)),
            );
            shared[3] += under_a.iter().filter(|o| under_b.contains(o)).count();

            // Sorted, so a repeated option shows up as two equal neighbours.
            let strictly_ascending = |list: &[Action]| list.windows(2).all(|w| w[0] < w[1]);
            let context = format!("moved = [{a:?}, {b:?}]");
            let fires: Vec<Action> = available_fires(&state, &rules, &board, side)
                .into_iter()
                .map(Action::Fire)
                .collect();
            let waves: Vec<Action> = available_waves(&state, &rules, &board, side)
                .into_iter()
                .map(Action::Wave)
                .collect();
            let saps: Vec<Action> = available_saps(&state, &rules, &board, side)
                .into_iter()
                .map(Action::Sap)
                .collect();
            assert!(
                strictly_ascending(&fires),
                "{context}: a fire offered twice"
            );
            assert!(
                strictly_ascending(&waves),
                "{context}: a wave offered twice"
            );
            assert!(strictly_ascending(&saps), "{context}: a sap offered twice");
            let launches = available_launches(&state, &rules, &board, side);
            assert!(
                launches.windows(2).all(|w| w[0] < w[1]),
                "{context}: a launch option offered twice"
            );
            let everything = legal_actions(&state, &rules, &board, side);
            assert!(
                strictly_ascending(&everything),
                "{context}: the full enumeration repeats an action"
            );
        }
    }
    for (count, ability) in shared.iter().zip(["fire", "wave", "sap", "launch"]) {
        assert!(
            *count > 0,
            "no {ability} option was ever relevant to both moved coordinates: {shared:?}"
        );
    }
}
