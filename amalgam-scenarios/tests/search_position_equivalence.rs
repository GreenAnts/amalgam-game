//! `SearchPosition`'s public contract, exercised from outside the engine
//! crate -- through its public API only -- against the project's own
//! fixtures: every built-in scenario, every prefix of every built-in saved
//! game, and mid-turn roots that carry a real game history.
//!
//! The reference for every check is the authoritative path: a clone of the
//! `GameState` and `apply_action`. Nothing here pins a fixture-dependent
//! node count (the `standard` fixture is a placeholder that will be
//! replaced); perft is compared *relatively* -- apply/undo against the
//! clone-based reference -- which stays true whatever the fixture holds.
//!
//! The position's own enumeration (`legal_actions_into`) is held to the same
//! standard at every node: it must equal `legal_actions` on the position's copy
//! *and* on the authoritative state, the one that carries real history and
//! never went through an undo.
//!
//! So is the way a search moves: `list_legal_actions` into an `ActionList` and
//! `apply_listed` by index, which skips the check that `apply` makes. Every
//! action of every node the list walks reach is applied from the list and
//! compared with the authoritative path, and the ways of using a list wrongly
//! are refused -- through the public API, which is all a search has.

use amalgam_engine::{
    apply_action, legal_actions, Action, ActionList, Board, GameState, Phase, Rules, SearchKey,
    SearchPosition, SearchPositionError,
};
use std::collections::{BTreeSet, HashMap};

use amalgam_scenarios::{
    builtin_names, builtin_saved_game_names, load_named, load_saved_game_named,
};

/// Everything observable about a position except its history.
fn assert_same_position(got: &GameState, want: &GameState, context: &str) {
    assert_eq!(got.pieces(), want.pieces(), "{context}: pieces");
    assert_eq!(got.phase(), want.phase(), "{context}: phase");
    assert_eq!(got.current_side(), want.current_side(), "{context}: side");
    assert_eq!(
        got.turn_number(),
        want.turn_number(),
        "{context}: turn number"
    );
    assert_eq!(got.turn(), want.turn(), "{context}: turn context");
    assert_eq!(got.last_win(), want.last_win(), "{context}: last win");
    assert_eq!(got.position_hash(), want.position_hash(), "{context}: hash");
}

#[derive(Default)]
struct Tally {
    transitions: u64,
    roots: u64,
    finished_roots_rejected: u64,
    /// Every Playing position visited, through both identities: the search
    /// key and the frozen replay identity carry the same information, so they
    /// must partition positions identically.
    replay_to_key: HashMap<u64, SearchKey>,
    key_to_replay: HashMap<SearchKey, u64>,
    /// Nodes whose enumeration through the position itself was checked, and
    /// which kinds of action those lists held: the fixtures are held to
    /// account for reaching every kind, not merely trusted to.
    enumerations: u64,
    kinds: BTreeSet<&'static str>,
    /// Finished games reached and enumerated (each must offer nothing).
    finished_enumerations: u64,
}

fn kind_of(action: &Action) -> &'static str {
    match action {
        Action::Move { .. } => "Move",
        Action::Swap(_) => "Swap",
        Action::Launch { .. } => "Launch",
        Action::Fire(_) => "Fire",
        Action::Wave(_) => "Wave",
        Action::Sap(_) => "Sap",
        Action::EndTurn => "EndTurn",
    }
}

impl Tally {
    fn observe_enumeration(&mut self, actions: &[Action]) {
        self.enumerations += 1;
        for action in actions {
            self.kinds.insert(kind_of(action));
        }
    }

    fn observe(&mut self, state: &GameState, key: SearchKey, context: &str) {
        if state.phase() != Phase::Playing {
            return; // a finished game's search key is deliberately coarser
        }
        let replay = state.position_hash();
        if let Some(previous) = self.replay_to_key.insert(replay, key) {
            assert_eq!(
                previous, key,
                "{context}: one replay identity, two search keys"
            );
        }
        if let Some(previous) = self.key_to_replay.insert(key, replay) {
            assert_eq!(
                previous, replay,
                "{context}: one search key, two replay identities"
            );
        }
    }
}

/// Depth-first exploration with real, nested apply/undo, checking every
/// transition against the reference path and every undo against the exact
/// position it must restore.
fn explore(
    position: &mut SearchPosition<'_>,
    reference: &GameState,
    depth: u32,
    budget: &mut usize,
    tally: &mut Tally,
) {
    if depth == 0 || position.phase() != Phase::Playing {
        return;
    }
    let (rules, board) = (position.rules(), position.board());
    let before = position.to_game_state();
    let side = position.side_to_move();
    let key_before = position.key();

    // The position enumerating itself, with no copy, must give exactly what the
    // clients get -- for a copy of this position, and for the authoritative
    // state it is supposed to equal. The walk then descends through *this*
    // list, so the pathway is what drives the exploration.
    let mut actions = Vec::new();
    position.legal_actions_into(&mut actions);
    assert_eq!(
        actions,
        legal_actions(&before, rules, board, side),
        "legal_actions_into differs from legal_actions on a copy of the position"
    );
    assert_eq!(
        actions,
        legal_actions(reference, rules, board, reference.current_side()),
        "legal_actions_into differs from legal_actions on the authoritative state"
    );
    tally.observe_enumeration(&actions);

    for action in &actions {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        tally.transitions += 1;

        let mut expected = reference.clone();
        apply_action(&mut expected, rules, board, side, action.clone())
            .expect("the reference accepts a legal action");
        let token = position
            .apply(action)
            .expect("apply accepts a legal action");

        let after = position.to_game_state();
        let context = format!("{action:?}");
        assert_same_position(&after, &expected, &context);
        assert!(
            after.history().is_empty(),
            "{context}: no history in search"
        );
        assert_eq!(after.validate(rules, board), Ok(()), "{context}: validate");

        // A win ends the game, and a finished game offers nothing. The buffer
        // starts out full, so this also shows an empty answer replaces it.
        if position.phase() == Phase::GameOver {
            let mut leftover = actions.clone();
            assert!(!leftover.is_empty());
            position.legal_actions_into(&mut leftover);
            assert!(
                leftover.is_empty(),
                "{context}: a finished game must offer no actions"
            );
            tally.finished_enumerations += 1;
        }

        // The incremental key, its from-scratch recomputation, and the key of a
        // position built from scratch on the reference state must all agree.
        assert_eq!(
            position.key(),
            position.recompute_key(),
            "{context}: recompute"
        );
        if after.phase() == Phase::Playing {
            let fresh = SearchPosition::new(&expected, rules, board).expect("a Playing state");
            assert_eq!(
                position.key(),
                fresh.key(),
                "{context}: key built from scratch"
            );
        }
        tally.observe(&after, position.key(), &context);

        explore(position, &expected, depth - 1, budget, tally);

        position.undo(token);
        assert_eq!(
            position.key(),
            key_before,
            "{context}: undo must restore the key"
        );
        assert_eq!(
            position.to_game_state(),
            before,
            "{context}: undo must restore the complete position"
        );
    }
}

/// Explore from `root`, if it is a valid search root; otherwise check that
/// it is refused for the right reason.
fn explore_root(
    root: &GameState,
    rules: &Rules,
    board: &Board,
    depth: u32,
    mut budget: usize,
    tally: &mut Tally,
) {
    match root.phase() {
        Phase::Playing => {
            let mut position = SearchPosition::new(root, rules, board)
                .expect("a Playing fixture position is a valid search root");
            assert!(position.to_game_state().history().is_empty());
            explore(&mut position, root, depth, &mut budget, tally);
            assert_eq!(position.depth(), 0);
            assert_same_position(&position.to_game_state(), root, "root after exploring");
            tally.roots += 1;
        }
        phase @ (Phase::Setup | Phase::GameOver) => {
            assert_eq!(
                SearchPosition::new(root, rules, board).unwrap_err(),
                SearchPositionError::NotPlaying(phase)
            );
            tally.finished_roots_rejected += 1;
        }
    }
}

/// What the walks through a list reached, so that the fixtures are held to
/// account for it.
#[derive(Default)]
struct ListedTally {
    lists: u64,
    applied: BTreeSet<&'static str>,
    transitions: u64,
    wins: u64,
}

/// [`explore`], driven the way a search is: the position lists its own actions
/// into one reused list per ply, and each is applied by index with no check of
/// its own. Everything it applies is compared with the authoritative path, and
/// the list has to apply again after every apply and undo that went by.
fn explore_listed(
    position: &mut SearchPosition<'_>,
    reference: &GameState,
    depth: u32,
    budget: &mut usize,
    lists: &mut Vec<ActionList>,
    tally: &mut ListedTally,
) {
    if depth == 0 || position.phase() != Phase::Playing {
        return;
    }
    let (rules, board) = (position.rules(), position.board());
    let before = position.to_game_state();
    let side = position.side_to_move();
    let key_before = position.key();

    let ply = position.depth();
    if lists.len() <= ply {
        lists.resize_with(ply + 1, ActionList::new);
    }
    let mut list = std::mem::take(&mut lists[ply]);
    position.list_legal_actions(&mut list);
    assert_eq!(
        &list[..],
        &legal_actions(&before, rules, board, side)[..],
        "list_legal_actions differs from legal_actions on a copy of the position"
    );
    assert_eq!(
        &list[..],
        &legal_actions(reference, rules, board, reference.current_side())[..],
        "list_legal_actions differs from legal_actions on the authoritative state"
    );
    tally.lists += 1;

    for index in 0..list.len() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        tally.transitions += 1;
        let action = list[index].clone();
        let context = format!("{action:?}");

        let mut expected = reference.clone();
        apply_action(&mut expected, rules, board, side, action.clone())
            .expect("the reference accepts a listed action");
        let token = position.apply_listed(&list, index);

        let after = position.to_game_state();
        assert_same_position(&after, &expected, &context);
        assert!(
            after.history().is_empty(),
            "{context}: no history in search"
        );
        assert_eq!(after.validate(rules, board), Ok(()), "{context}: validate");
        assert_eq!(
            position.key(),
            position.recompute_key(),
            "{context}: recompute"
        );
        if after.phase() == Phase::Playing {
            let fresh = SearchPosition::new(&expected, rules, board).expect("a Playing state");
            assert_eq!(
                position.key(),
                fresh.key(),
                "{context}: key built from scratch"
            );
        } else {
            tally.wins += 1;
        }
        tally.applied.insert(kind_of(&action));

        explore_listed(position, &expected, depth - 1, budget, lists, tally);

        position.undo(token);
        assert_eq!(
            position.key(),
            key_before,
            "{context}: undo must restore the key"
        );
        assert_eq!(
            position.to_game_state(),
            before,
            "{context}: undo must restore the complete position"
        );
        // The list is applied from again at the top of the next iteration, with
        // an apply and its undo -- and, below, a whole subtree -- gone by since
        // it was made. That it is accepted is the claim.
    }
    lists[ply] = list;
}

#[test]
fn every_builtin_scenario_round_trips_against_the_reference() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let mut tally = Tally::default();
    for name in builtin_names() {
        let initial = load_named(name)
            .expect("scenario loads")
            .to_game_state_with_rules(&board, &rules)
            .expect("scenario builds");
        explore_root(&initial, &rules, &board, 3, 1_500, &mut tally);

        // Mid-turn roots: real positions in the middle of a turn, each
        // carrying the history that got it there.
        let mut mid_turn = 0;
        if initial.phase() == Phase::Playing {
            for action in legal_actions(&initial, &rules, &board, initial.current_side()) {
                let mut next = initial.clone();
                apply_action(&mut next, &rules, &board, initial.current_side(), action)
                    .expect("a legal action applies");
                if next.phase() == Phase::Playing && next.current_side() == initial.current_side() {
                    assert!(
                        !next.history().is_empty(),
                        "the mid-turn root has a history"
                    );
                    explore_root(&next, &rules, &board, 2, 500, &mut tally);
                    mid_turn += 1;
                    if mid_turn == 3 {
                        break;
                    }
                }
            }
        }
    }
    assert!(tally.roots >= builtin_names().len() as u64);
    assert!(
        tally.transitions > 1_000,
        "explored only {}",
        tally.transitions
    );
    // One enumeration per interior node, so far fewer than transitions (one
    // per child). The floor only has to catch a walk that stopped descending.
    assert!(
        tally.enumerations > 100,
        "checked the enumeration of only {} positions",
        tally.enumerations
    );
    for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
        assert!(
            tally.kinds.contains(kind),
            "no built-in scenario ever offered a {kind}: {:?}",
            tally.kinds
        );
    }
    assert!(
        tally.finished_enumerations > 0,
        "no built-in scenario ever reached a finished game to enumerate"
    );
    eprintln!(
        "scenarios: {} roots, {} transitions checked, {} enumerations compared, {} finished games enumerated",
        tally.roots, tally.transitions, tally.enumerations, tally.finished_enumerations
    );
}

#[test]
fn every_builtin_scenario_applies_by_index_from_a_list_as_the_reference_does() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let mut tally = ListedTally::default();
    let mut lists = Vec::new();
    let mut roots = 0;
    let mut walk = |root: &GameState, depth: u32, budget: usize| {
        let mut position = SearchPosition::new(root, &rules, &board)
            .expect("a Playing fixture position is a valid search root");
        let mut budget = budget;
        explore_listed(
            &mut position,
            root,
            depth,
            &mut budget,
            &mut lists,
            &mut tally,
        );
        assert_eq!(position.depth(), 0);
        assert_same_position(&position.to_game_state(), root, "root after exploring");
        roots += 1;
    };
    for name in builtin_names() {
        let initial = load_named(name)
            .expect("scenario loads")
            .to_game_state_with_rules(&board, &rules)
            .expect("scenario builds");
        if initial.phase() != Phase::Playing {
            continue;
        }
        walk(&initial, 3, 1_500);

        // Mid-turn roots, which carry the history that got them there.
        let mut mid_turn = 0;
        for action in legal_actions(&initial, &rules, &board, initial.current_side()) {
            let mut next = initial.clone();
            apply_action(&mut next, &rules, &board, initial.current_side(), action)
                .expect("a legal action applies");
            if next.phase() == Phase::Playing && next.current_side() == initial.current_side() {
                walk(&next, 2, 500);
                mid_turn += 1;
                if mid_turn == 3 {
                    break;
                }
            }
        }
    }
    assert!(roots >= builtin_names().len(), "walked only {roots} roots");
    assert!(
        tally.transitions > 1_000,
        "applied only {} actions from a list",
        tally.transitions
    );
    for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
        assert!(
            tally.applied.contains(kind),
            "no built-in scenario ever applied a {kind} from a list: {:?}",
            tally.applied
        );
    }
    assert!(
        tally.wins > 0,
        "no built-in scenario ever reached a win by applying from a list"
    );
    eprintln!(
        "scenarios by index: {} roots, {} lists, {} listed applies compared, {} wins",
        roots, tally.lists, tally.transitions, tally.wins
    );
}

#[test]
fn every_prefix_of_every_saved_game_is_a_valid_root_or_is_refused_for_the_right_reason() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let mut tally = Tally::default();
    for name in builtin_saved_game_names() {
        let saved = load_saved_game_named(name).expect("saved game loads");
        for records in 0..=saved.history.len() {
            let state = saved
                .to_game_state_at(&board, &rules, records)
                .expect("a prefix of a saved game replays");
            // These roots come out of real replay, so they carry real history.
            explore_root(&state, &rules, &board, 2, 200, &mut tally);
        }
    }
    assert!(tally.roots > 0);
    assert!(
        tally.enumerations > 0,
        "no saved-game prefix had its enumeration checked"
    );
    assert!(
        tally.finished_enumerations > 0,
        "no saved-game prefix ever reached a finished game to enumerate"
    );
    assert!(
        tally.finished_roots_rejected > 0,
        "the finished saved games (goal_win, elimination_win) must be refused as roots"
    );
    eprintln!(
        "saved games: {} roots explored, {} finished/setup roots refused, {} transitions, {} finished games enumerated",
        tally.roots, tally.finished_roots_rejected, tally.transitions, tally.finished_enumerations
    );
}

fn perft_reference(state: &GameState, rules: &Rules, board: &Board, depth: u32) -> u64 {
    if depth == 0 || state.phase() != Phase::Playing {
        return 1;
    }
    let side = state.current_side();
    let actions = legal_actions(state, rules, board, side);
    if depth == 1 {
        return actions.len() as u64;
    }
    let mut nodes = 0;
    for action in actions {
        let mut next = state.clone();
        apply_action(&mut next, rules, board, side, action).expect("legal");
        nodes += perft_reference(&next, rules, board, depth - 1);
    }
    nodes
}

/// The way a search walks: the position enumerates itself -- no copy of it per
/// node -- into one reused list per ply, and each action is applied and undone.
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
        let mut nodes = 0;
        for action in &actions {
            let token = position.apply(action).expect("legal");
            nodes += perft_search(position, depth - 1, lists);
            position.undo(token);
        }
        nodes
    };
    lists[ply] = actions;
    nodes
}

/// The way a search walks now: the position lists itself into one reused list
/// per ply, and each action is applied by index and undone.
fn perft_listed(position: &mut SearchPosition<'_>, depth: u32, lists: &mut Vec<ActionList>) -> u64 {
    if depth == 0 || position.phase() != Phase::Playing {
        return 1;
    }
    let ply = position.depth();
    if lists.len() <= ply {
        lists.resize_with(ply + 1, ActionList::new);
    }
    let mut list = std::mem::take(&mut lists[ply]);
    position.list_legal_actions(&mut list);
    let nodes = if depth == 1 {
        list.len() as u64
    } else {
        let mut nodes = 0;
        for index in 0..list.len() {
            let token = position.apply_listed(&list, index);
            nodes += perft_listed(position, depth - 1, lists);
            position.undo(token);
        }
        nodes
    };
    lists[ply] = list;
    nodes
}

#[test]
fn perft_by_apply_and_undo_matches_the_clone_based_reference_on_every_playing_fixture() {
    let (rules, board) = (Rules::standard(), Board::standard());
    for name in builtin_names() {
        let root = load_named(name)
            .expect("scenario loads")
            .to_game_state_with_rules(&board, &rules)
            .expect("scenario builds");
        if root.phase() != Phase::Playing {
            continue;
        }
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut lists = Vec::new();
        let mut listed_lists = Vec::new();
        // The larger fixtures branch widely, so they get one ply less.
        let max_depth = if name == "standard" { 3 } else { 4 };
        for depth in 1..=max_depth {
            let reference = perft_reference(&root, &rules, &board, depth);
            let searched = perft_search(&mut position, depth, &mut lists);
            assert_eq!(searched, reference, "{name}: perft({depth})");
            assert_eq!(position.depth(), 0);
            assert_same_position(&position.to_game_state(), &root, name);

            let listed = perft_listed(&mut position, depth, &mut listed_lists);
            assert_eq!(listed, reference, "{name}: perft({depth}) by index");
            assert_eq!(position.depth(), 0);
            assert_same_position(&position.to_game_state(), &root, name);
        }
    }
}

/// A token is good only for the position that issued it. Two positions built
/// from the same root, each having applied the same first action, hold tokens
/// that agree on everything but where they came from; handing one to the
/// other must be refused, not silently accepted. A search juggling several
/// positions (one per thread, say) that mixed two up would otherwise desync
/// without any visible failure.
#[test]
#[should_panic(expected = "different SearchPosition")]
fn a_token_from_another_position_is_refused_through_the_public_api() {
    let (rules, board) = (Rules::standard(), Board::standard());
    let root = load_named("standard")
        .expect("scenario loads")
        .to_game_state_with_rules(&board, &rules)
        .expect("scenario builds");
    let action = legal_actions(&root, &rules, &board, root.current_side())
        .into_iter()
        .next()
        .expect("the opening offers a move");
    let mut a = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut b = SearchPosition::new(&root, &rules, &board).unwrap();
    let _own = a.apply(&action).unwrap();
    let foreign = b.apply(&action).unwrap();
    a.undo(foreign);
}

/// The opening position of the `standard` fixture and a first action in it:
/// all these tests need is some position that offers something.
fn some_root_and_action() -> (Rules, Board, GameState, Action) {
    let (rules, board) = (Rules::standard(), Board::standard());
    let root = load_named("standard")
        .expect("scenario loads")
        .to_game_state_with_rules(&board, &rules)
        .expect("scenario builds");
    let action = legal_actions(&root, &rules, &board, root.current_side())
        .into_iter()
        .next()
        .expect("the opening offers a move");
    (rules, board, root, action)
}

/// A list is good for one state of one position. Once the position has moved
/// on, applying from it must be refused -- a search that kept a list across an
/// apply would otherwise play an action the new position never offered.
#[test]
#[should_panic(expected = "another state of this position")]
fn a_list_made_before_an_apply_is_refused_through_the_public_api() {
    let (rules, board, root, _) = some_root_and_action();
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut list = ActionList::new();
    position.list_legal_actions(&mut list);
    let _first = position.apply_listed(&list, 0);
    let _second = position.apply_listed(&list, 0);
}

/// Two positions built from the same root list identical actions at the same
/// depth; a list is still only good for the one that made it.
#[test]
#[should_panic(expected = "different SearchPosition")]
fn a_list_from_another_position_is_refused_through_the_public_api() {
    let (rules, board, root, _) = some_root_and_action();
    let mut a = SearchPosition::new(&root, &rules, &board).unwrap();
    let b = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut from_b = ActionList::new();
    b.list_legal_actions(&mut from_b);
    let _ = a.apply_listed(&from_b, 0);
}

#[test]
#[should_panic(expected = "never been filled")]
fn a_list_that_was_never_filled_is_refused_through_the_public_api() {
    let (rules, board, root, _) = some_root_and_action();
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let _ = position.apply_listed(&ActionList::new(), 0);
}

#[test]
#[should_panic(expected = "out of range")]
fn an_index_past_the_end_of_a_list_is_refused_through_the_public_api() {
    let (rules, board, root, _) = some_root_and_action();
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut list = ActionList::new();
    position.list_legal_actions(&mut list);
    let _ = position.apply_listed(&list, list.len());
}

/// What a list holds is read-only and in the engine's canonical order, and the
/// first of it is the action `legal_actions` puts first: the order a search's
/// first-best tie-break depends on.
#[test]
fn a_list_holds_the_clients_actions_in_the_clients_order() {
    let (rules, board, root, first) = some_root_and_action();
    let position = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut list = ActionList::new();
    position.list_legal_actions(&mut list);
    assert_eq!(
        &list[..],
        &legal_actions(&root, &rules, &board, root.current_side())[..]
    );
    assert_eq!(list.first(), Some(&first));
    assert!(list.windows(2).all(|pair| pair[0] < pair[1]));
}
