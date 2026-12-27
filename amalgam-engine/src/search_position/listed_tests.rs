//! Applying from a list the position made, against applying the same action the
//! checked way.
//!
//! `SearchPosition::apply_listed` skips one check that `apply` makes: that the
//! action is among the options on offer, which would re-run the very option
//! enumerators the action was just listed by. Two things have to be true for
//! that to be sound, and this file holds each to account on its own.
//!
//! 1. **Skipping changes nothing.** Every action of every node a walk reaches is
//!    applied three ways -- to a clone with `turn::apply_action` (the
//!    authoritative path), to the position itself with the checked
//!    `apply_reporting` (then taken straight back), and with
//!    `apply_listed_reporting` -- and the three must agree on the outcome, the
//!    resulting position, its key (against the from-scratch oracle), the journal
//!    it leaves and the token it returns. A debug build also re-runs the skipped
//!    check inside every listed apply, so the walks re-prove the claim as well
//!    as the result.
//! 2. **A list cannot be used where it does not hold.** Every way of holding a
//!    list wrongly -- never filled, filled by another position, made for a state
//!    the position has left, indexed past its end -- is refused by a panic, in
//!    every build, before anything changes; and a list that has gone stale is
//!    good again once the position is back in the state it was made for.
//!
//! The walks assert their own coverage, so a corpus that quietly stops reaching
//! a case fails instead of passing vacuously, and each test here is meant to
//! fail when the code it guards is broken on purpose: when the fast path
//! changes, break it that way again rather than trusting a green run.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;
use crate::test_support::{
    assert_pieces_coherent, assert_same_except_history, kind_name, launch_then_fire_position,
    pick_ability_biased, random_position, swap_then_fire_position, the_fire, the_launch, Rng,
};
use crate::turn::{apply_action, legal_actions};

fn fixtures() -> (Rules, Board) {
    (Rules::standard(), Board::standard())
}

/// Everything about a position that a refused call has to leave alone.
#[derive(Debug, PartialEq)]
struct Untouched {
    state: GameState,
    key: SearchKey,
    depth: usize,
    /// The count of applies ever made: a refused apply is not one.
    generation: u64,
    journal: usize,
}

impl Untouched {
    fn of(position: &SearchPosition<'_>) -> Self {
        Untouched {
            state: position.to_game_state(),
            key: position.key(),
            depth: position.depth(),
            generation: position.generation,
            journal: position.journal.len(),
        }
    }
}

/// The text a caught panic carried.
fn message_of(payload: Box<dyn Any + Send>) -> String {
    match payload.downcast::<String>() {
        Ok(text) => *text,
        Err(payload) => match payload.downcast::<&str>() {
            Ok(text) => (*text).to_string(),
            Err(_) => "<a panic that carried no text>".to_string(),
        },
    }
}

/// Offer `list[index]` to `position`, and require that it is refused -- by a
/// panic -- with the position exactly as it was. Returns the refusal's message,
/// so a test can say *why* it was refused.
fn refused(position: &mut SearchPosition<'_>, list: &ActionList, index: usize) -> String {
    let before = Untouched::of(position);
    let attempt = catch_unwind(AssertUnwindSafe(|| position.apply_listed(list, index)));
    let payload = match attempt {
        Err(payload) => payload,
        Ok(_) => panic!(
            "a list that does not hold for this position was applied from (index {index}, \
             stamp {:?}, the position's {:?})",
            list.stamp(),
            position.stamp()
        ),
    };
    assert_eq!(
        Untouched::of(position),
        before,
        "a refused apply must change nothing"
    );
    message_of(payload)
}

/// What an apply put in the journal, as `(coordinate, what it held before)`.
fn journal_since(position: &SearchPosition<'_>, start: usize) -> Vec<(Coord, Option<Piece>)> {
    position.journal[start..]
        .iter()
        .map(|change| (change.coord, change.old))
        .collect()
}

/// The index of `wanted` in `list`.
fn index_of(list: &ActionList, wanted: &Action) -> usize {
    list.iter()
        .position(|action| action == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} is not in the list"))
}

// ---- the walks: skipping the check changes nothing ----------------------------

/// What the walks reached, so the corpus can be held to account.
#[derive(Default)]
struct Seen {
    /// Lists made and compared with the references.
    lists: u64,
    /// Listed applies, by the kind of action applied.
    applied: BTreeMap<&'static str, u64>,
    /// The turn stages those applies were made at.
    stages: BTreeSet<String>,
    /// Listed applies that won the game.
    wins: u64,
    /// ... that ended the turn, and that left it open for another action.
    turn_ended: u64,
    turn_kept: u64,
    /// Listed ability follow-ups at nodes whose turn had moved two coordinates:
    /// the merge of two moved coordinates' options is what the check it skipped
    /// would have run over.
    two_moved_follow_ups: u64,
    /// Listed Launches from an option with two or more targets, so that "one
    /// action per target" is more than one case.
    wide_launches: u64,
    /// Lists applied from again after an apply and its undo had gone by.
    reused_after_undo: u64,
    /// Lists shown to be refused while the position stood one apply further on.
    stale_while_advanced: u64,
    /// Empty lists made at finished games.
    finished_lists: u64,
}

impl Seen {
    fn assert_exercised(&self) {
        for kind in ["Move", "Swap", "Launch", "Fire", "Wave", "Sap", "EndTurn"] {
            assert!(
                self.applied.get(kind).copied().unwrap_or(0) > 0,
                "no listed apply was ever a {kind}: {:?}",
                self.applied
            );
        }
        for stage in ["Start", "PostPrimary", "PostLaunch"] {
            assert!(
                self.stages.contains(stage),
                "no listed apply was ever made at turn stage {stage}: {:?}",
                self.stages
            );
        }
        assert!(self.wins > 0, "no listed apply ever won the game");
        assert!(
            self.turn_ended > 0 && self.turn_kept > 0,
            "need listed applies that end the turn and ones that leave it open \
             (ended {}, kept {})",
            self.turn_ended,
            self.turn_kept
        );
        assert!(
            self.two_moved_follow_ups > 0,
            "no listed ability follow-up at a node with two moved coordinates"
        );
        assert!(self.wide_launches > 0, "no listed Launch with 2+ targets");
        assert!(
            self.finished_lists > 0,
            "no list was ever made at a finished game"
        );
        assert!(
            self.stale_while_advanced > 200,
            "only {} stale-list refusals were observed",
            self.stale_while_advanced
        );
        assert!(self.lists > 300, "only {} lists were made", self.lists);
        assert!(
            self.reused_after_undo > 1_000,
            "only {} listed applies were checked",
            self.reused_after_undo
        );
    }
}

/// A depth-first walk that works the way a search does -- one list per ply,
/// reused for every node at that ply -- and applies every action it descends
/// into by all three routes.
struct Walk<'a> {
    rules: &'a Rules,
    board: &'a Board,
    rng: Rng,
    /// How many children each node descends into; `None` is every child.
    fanout: Option<usize>,
    /// One list per ply. Taken out while its node is explored and put back
    /// afterwards, the way a search that owns its buffers has to.
    lists: Vec<ActionList>,
    /// Scratch for the plain `Vec` enumeration the list is compared with.
    plain: Vec<Action>,
    seen: Seen,
}

impl<'a> Walk<'a> {
    fn new(rules: &'a Rules, board: &'a Board, seed: u64) -> Self {
        Walk {
            rules,
            board,
            rng: Rng::new(seed),
            fanout: None,
            lists: Vec::new(),
            plain: Vec::new(),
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
        assert!(pos.journal.is_empty() && pos.frames.is_empty());
    }

    fn node(&mut self, pos: &mut SearchPosition<'_>, reference: &GameState, depth_left: u32) {
        let ply = pos.depth();
        if self.lists.len() <= ply {
            self.lists.resize_with(ply + 1, ActionList::new);
        }
        let mut list = std::mem::take(&mut self.lists[ply]);
        self.make_and_check(pos, reference, &mut list);

        if depth_left > 0 && pos.phase() == Phase::Playing {
            for (turn, index) in self.children(&list).into_iter().enumerate() {
                self.apply_three_ways(pos, reference, &list, index, depth_left, turn == 0);
            }
        }
        self.lists[ply] = list;
    }

    /// The children to descend into, as indexes into `list`: all of them, or a
    /// seeded sample biased towards the abilities (plain moves would otherwise
    /// crowd out the multi-stage turns).
    fn children(&mut self, list: &ActionList) -> Vec<usize> {
        match self.fanout {
            None => (0..list.len()).collect(),
            Some(fanout) => {
                let mut chosen = BTreeSet::new();
                for _ in 0..fanout.min(list.len()) {
                    let picked = pick_ability_biased(list, &mut self.rng);
                    chosen.insert(index_of(list, picked));
                }
                chosen.into_iter().collect()
            }
        }
    }

    /// Make `list` for `pos` -- over whatever the previous node at this ply left
    /// in it -- and hold it to everything it has to equal.
    fn make_and_check(
        &mut self,
        pos: &SearchPosition<'_>,
        reference: &GameState,
        list: &mut ActionList,
    ) {
        let (rules, board) = (self.rules, self.board);
        let before = Untouched::of(pos);
        let context = format!(
            "depth {}, stage {:?}, hash {:016x}",
            pos.depth(),
            pos.turn_stage(),
            before.state.position_hash()
        );

        pos.list_legal_actions(list);

        // Listing reads the position and changes nothing.
        assert_eq!(
            Untouched::of(pos),
            before,
            "{context}: listing changed the position"
        );
        // The stamp names this very state, and nothing was left over from the
        // node this list was last made for.
        assert_eq!(
            list.stamp(),
            Some(pos.stamp()),
            "{context}: the stamp does not name the state that was listed"
        );

        // The same actions, in the same order, that every other door gives.
        let want = legal_actions(reference, rules, board, reference.current_side());
        assert_eq!(
            &list[..],
            &want[..],
            "{context}: differs from legal_actions on the authoritative state"
        );
        pos.legal_actions_into(&mut self.plain);
        assert_eq!(
            &list[..],
            &self.plain[..],
            "{context}: differs from legal_actions_into"
        );
        assert!(
            list.windows(2).all(|pair| pair[0] < pair[1]),
            "{context}: not strictly ascending"
        );

        self.seen.lists += 1;
        if pos.phase() != Phase::Playing {
            assert!(list.is_empty(), "{context}: a finished game lists nothing");
            self.seen.finished_lists += 1;
        }
    }

    /// Apply `list[index]` to the authoritative clone, to `pos` the checked way
    /// (taking it straight back), and to `pos` from the list; compare all three;
    /// descend; and come back.
    fn apply_three_ways(
        &mut self,
        pos: &mut SearchPosition<'_>,
        reference: &GameState,
        list: &ActionList,
        index: usize,
        depth_left: u32,
        check_stale: bool,
    ) {
        let (rules, board) = (self.rules, self.board);
        let side = pos.side_to_move();
        let action = list[index].clone();
        let context = format!("{} #{index} at depth {}", kind_name(&action), pos.depth());
        let before = Untouched::of(pos);
        let stage = format!("{:?}", pos.turn_stage());
        let two_moved = pos.moved().len() == 2;

        // 1. The authoritative path: a clone, and `apply_action`.
        let mut expected = reference.clone();
        let expected_outcome = apply_action(&mut expected, rules, board, side, action.clone())
            .unwrap_or_else(|e| panic!("{context}: the reference rejected a listed action: {e:?}"));

        // 2. The checked apply on the position itself, taken straight back.
        let (checked_token, checked_outcome) = pos.apply_reporting(&action).unwrap_or_else(|e| {
            panic!("{context}: the checked apply rejected a listed action: {e:?}")
        });
        let checked_state = pos.to_game_state();
        let checked_key = pos.key();
        let checked_journal = journal_since(pos, before.journal);
        let (checked_depth, checked_journal_end, checked_generation) = (
            checked_token.depth,
            checked_token.journal_end,
            checked_token.generation,
        );
        pos.undo(checked_token);
        assert_eq!(
            Untouched {
                generation: before.generation,
                ..Untouched::of(pos)
            },
            before,
            "{context}: undoing the checked apply must restore the position"
        );
        assert_eq!(
            pos.generation,
            before.generation + 1,
            "{context}: an apply's number is spent, undone or not"
        );

        // 3. The listed apply, from a list that has now lived through an apply
        //    and its undo, and so has to have gone stale and come back.
        assert_eq!(
            list.stamp(),
            Some(pos.stamp()),
            "{context}: the list no longer names the position after an apply and its undo"
        );
        let (token, outcome) = pos.apply_listed_reporting(list, index);
        self.seen.reused_after_undo += 1;

        assert_eq!(
            outcome, expected_outcome,
            "{context}: outcome against the authoritative state"
        );
        assert_eq!(
            outcome, checked_outcome,
            "{context}: outcome against the checked apply"
        );
        let after = pos.to_game_state();
        assert_same_except_history(&after, &expected, &context);
        assert_eq!(
            after, checked_state,
            "{context}: position against the checked apply"
        );
        assert!(
            after.history().is_empty() && pos.state.history.is_empty(),
            "{context}: a search position must never grow a history"
        );
        assert_eq!(after.validate(rules, board), Ok(()), "{context}: validate");
        assert_eq!(
            pos.key(),
            checked_key,
            "{context}: key against the checked apply"
        );
        assert_eq!(pos.key(), pos.recompute_key(), "{context}: incremental key");
        assert_eq!(
            pos.key().as_u64(),
            identity::fresh_key(&expected),
            "{context}: key of the reference state"
        );
        assert_eq!(
            journal_since(pos, before.journal),
            checked_journal,
            "{context}: the journal it leaves"
        );
        assert_eq!(
            (token.depth, token.journal_end),
            (checked_depth, checked_journal_end),
            "{context}: the token's depth and journal boundary"
        );
        assert_eq!(
            token.generation,
            checked_generation + 1,
            "{context}: the token's generation is the next one"
        );
        assert_eq!(pos.depth(), before.depth + 1, "{context}: depth");

        // Coverage.
        *self.seen.applied.entry(kind_name(&action)).or_default() += 1;
        self.seen.stages.insert(stage);
        if after.phase() == Phase::GameOver {
            self.seen.wins += 1;
        } else if after.current_side() == side {
            self.seen.turn_kept += 1;
        } else {
            self.seen.turn_ended += 1;
        }
        if two_moved
            && matches!(
                action,
                Action::Launch { .. } | Action::Fire(_) | Action::Wave(_) | Action::Sap(_)
            )
        {
            self.seen.two_moved_follow_ups += 1;
        }
        if matches!(&action, Action::Launch { option, .. } if option.targets.len() >= 2) {
            self.seen.wide_launches += 1;
        }

        // One apply further on, the list it came from is not this position's.
        // Done once per node: each refusal is a caught panic.
        if check_stale {
            let message = refused(pos, list, index);
            assert!(
                message.contains("another state of this position"),
                "{context}: refused, but for the wrong reason: {message}"
            );
            self.seen.stale_while_advanced += 1;
        }

        self.node(pos, &expected, depth_left - 1);

        pos.undo(token);
        assert_pieces_coherent(&pos.state, &format!("{context}: after undo"));
        assert_eq!(
            Untouched {
                generation: before.generation,
                ..Untouched::of(pos)
            },
            before,
            "{context}: undo must restore the complete position"
        );
        assert_eq!(
            list.stamp(),
            Some(pos.stamp()),
            "{context}: the list must name the position again once it is back"
        );
    }
}

#[test]
fn applying_by_index_equals_the_checked_apply_and_the_reference_at_every_node_of_a_tree_walk() {
    let (rules, board) = fixtures();
    let mut walk = Walk::new(&rules, &board, 0x115E_D001);

    // Hand-authored positions, walked exhaustively: they reach the multi-stage
    // turns (launch then fire, swap then fire, a win) that a sampled walk
    // through random clusters would have to be lucky to find.
    walk.from(&launch_then_fire_position(&board, true), 2);
    walk.from(&launch_then_fire_position(&board, false), 2);
    // Few pieces, so a third ply is cheap: swap, then every follow-up the two
    // moved coordinates offer, then the other side's reply.
    walk.from(&swap_then_fire_position(&board), 3);
    // They exist to reach particular cases on purpose; if one stops doing so,
    // that fails here and is not papered over by a random cluster below.
    assert!(
        walk.seen.stages.contains("PostLaunch"),
        "launch-then-fire no longer reaches PostLaunch"
    );
    assert!(
        walk.seen.wins > 0,
        "launch-then-fire (opponent without a spare piece) no longer reaches a win"
    );
    assert!(
        walk.seen.two_moved_follow_ups > 0,
        "swap-then-fire no longer reaches an ability follow-up after a swap"
    );

    // Dense random clusters, sampled with a bias towards the abilities.
    walk.fanout = Some(4);
    let mut rng = Rng::new(0x115E_D002);
    for _ in 0..40 {
        walk.from(&random_position(&mut rng, &board), 3);
    }

    let seen = &walk.seen;
    eprintln!(
        "lists={} applied={:?} stages={:?} wins={} turn_ended={} turn_kept={} \
         two_moved_follow_ups={} wide_launches={} reused_after_undo={} stale_while_advanced={} \
         finished_lists={}",
        seen.lists,
        seen.applied,
        seen.stages,
        seen.wins,
        seen.turn_ended,
        seen.turn_kept,
        seen.two_moved_follow_ups,
        seen.wide_launches,
        seen.reused_after_undo,
        seen.stale_while_advanced,
        seen.finished_lists
    );
    seen.assert_exercised();
}

/// Whole games rather than a tree: random playouts applied by index through one
/// reused list per ply, every step compared with the authoritative state, then
/// unwound -- with each ply's list good again as the position comes back to it.
#[test]
fn deep_playouts_by_index_match_the_reference_and_every_list_is_good_again_on_the_way_back() {
    let (rules, board) = fixtures();
    let mut rng = Rng::new(0x115E_D003);
    let mut lists: Vec<ActionList> = Vec::new();
    let (mut deepest, mut applied) = (0, 0u64);
    let mut kinds = BTreeSet::new();
    for _ in 0..60 {
        let root = random_position(&mut rng, &board);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
        let mut reference = root.clone();
        let mut tokens = Vec::new();

        loop {
            let ply = position.depth();
            if lists.len() <= ply {
                lists.resize_with(ply + 1, ActionList::new);
            }
            position.list_legal_actions(&mut lists[ply]);
            assert_eq!(
                &lists[ply][..],
                &legal_actions(&reference, &rules, &board, reference.current_side())[..],
                "ply {ply}: differs from the authoritative state"
            );
            if lists[ply].is_empty() || ply == 60 {
                break;
            }

            let picked = pick_ability_biased(&lists[ply], &mut rng);
            let index = index_of(&lists[ply], picked);
            let action = lists[ply][index].clone();
            let side = position.side_to_move();
            let expected = apply_action(&mut reference, &rules, &board, side, action.clone())
                .expect("the reference accepts a listed action");
            let (token, outcome) = position.apply_listed_reporting(&lists[ply], index);
            assert_eq!(outcome, expected, "ply {ply}: outcome");
            assert_same_except_history(&position.to_game_state(), &reference, "playout");
            assert_eq!(position.key(), position.recompute_key(), "ply {ply}: key");
            assert_eq!(
                position.key().as_u64(),
                identity::fresh_key(&reference),
                "ply {ply}: key of the reference state"
            );
            assert!(position.state.history.is_empty());
            kinds.insert(kind_name(&action));
            tokens.push(token);
            applied += 1;
        }
        deepest = deepest.max(tokens.len());

        while let Some(token) = tokens.pop() {
            position.undo(token);
            assert_pieces_coherent(&position.state, "unwinding a playout");
            let ply = position.depth();
            assert_eq!(
                lists[ply].stamp(),
                Some(position.stamp()),
                "unwinding to depth {ply}: that ply's list must name the position again"
            );
        }
        assert_eq!(position.to_game_state(), root);
        assert!(position.journal.is_empty() && position.frames.is_empty());
    }
    assert!(
        deepest >= 30,
        "the playouts never got deep (deepest: {deepest})"
    );
    assert!(applied > 1_000, "only {applied} listed applies");
    for kind in ["Move", "Launch", "Fire", "EndTurn"] {
        assert!(kinds.contains(kind), "no playout ever applied a {kind}");
    }
}

// ---- a list cannot be used where it does not hold ---------------------------------

#[test]
fn a_list_that_was_never_filled_is_refused() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();

    for list in [ActionList::new(), ActionList::default()] {
        assert!(list.is_empty() && list.stamp().is_none());
        let message = refused(&mut position, &list, 0);
        assert!(message.contains("never been filled"), "{message}");
    }
}

/// The lineage is what tells two positions apart: built from the same root and
/// brought to the same depth and generation, they make lists that agree on
/// everything else -- the actions and the rest of the stamp. A list made by one
/// must not be good for the other.
#[test]
fn a_list_made_by_another_position_is_refused_even_when_the_two_are_alike() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut a = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut b = SearchPosition::new(&root, &rules, &board).unwrap();
    let (mut from_a, mut from_b) = (ActionList::new(), ActionList::new());

    a.list_legal_actions(&mut from_a);
    b.list_legal_actions(&mut from_b);
    assert_eq!(&from_a[..], &from_b[..], "alike in everything but identity");
    let (stamp_a, stamp_b) = (from_a.stamp().unwrap(), from_b.stamp().unwrap());
    assert_eq!(
        (stamp_a.depth, stamp_a.generation),
        (stamp_b.depth, stamp_b.generation)
    );
    assert_ne!(stamp_a.lineage, stamp_b.lineage);
    assert!(refused(&mut a, &from_b, 0).contains("different SearchPosition"));
    assert!(refused(&mut b, &from_a, 0).contains("different SearchPosition"));

    // Still so after both have applied the same action: same depth, same
    // generation, same state, and still two positions.
    let launch = index_of(&from_a, &the_launch(&root, &rules, &board));
    let token_a = a.apply_listed(&from_a, launch);
    let token_b = b.apply_listed(&from_b, launch);
    a.list_legal_actions(&mut from_a);
    b.list_legal_actions(&mut from_b);
    assert_eq!(&from_a[..], &from_b[..]);
    assert!(refused(&mut a, &from_b, 0).contains("different SearchPosition"));
    assert!(refused(&mut b, &from_a, 0).contains("different SearchPosition"));

    // One list can serve one position and then the other, because making it
    // replaces the stamp along with the actions.
    b.list_legal_actions(&mut from_a);
    assert!(refused(&mut a, &from_a, 0).contains("different SearchPosition"));
    let own = b.apply_listed(&from_a, 0);
    b.undo(own);
    b.undo(token_b);
    a.undo(token_a);
}

#[test]
fn a_list_goes_stale_when_the_position_moves_and_is_good_again_when_it_moves_back() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let stale = "another state of this position";

    let mut at_root = ActionList::new();
    position.list_legal_actions(&mut at_root);
    let launch = index_of(&at_root, &the_launch(&root, &rules, &board));
    let first = position.apply_listed(&at_root, launch);
    assert_eq!(position.depth(), 1);
    assert!(refused(&mut position, &at_root, 0).contains(stale));

    let mut at_one = ActionList::new();
    position.list_legal_actions(&mut at_one);
    let end = index_of(&at_one, &Action::EndTurn);
    let second = position.apply_listed(&at_one, end);
    assert_eq!(position.depth(), 2);
    assert!(refused(&mut position, &at_root, 0).contains(stale));
    assert!(refused(&mut position, &at_one, 0).contains(stale));

    let mut at_two = ActionList::new();
    position.list_legal_actions(&mut at_two);
    assert!(
        !at_two.is_empty(),
        "the other side has moves, so the list is not trivially refused"
    );

    // Back to depth 1: that list is good again; the root's and the deeper one
    // are not.
    position.undo(second);
    assert!(refused(&mut position, &at_root, 0).contains(stale));
    assert!(refused(&mut position, &at_two, 0).contains(stale));
    let again = position.apply_listed(&at_one, end);
    position.undo(again);

    // Back to the root.
    position.undo(first);
    assert!(refused(&mut position, &at_one, 0).contains(stale));
    let third = position.apply_listed(&at_root, 0);
    position.undo(third);
    assert_eq!(position.to_game_state(), root);

    // Filling a list again replaces what it was made for: the same storage,
    // now good for the deeper state only.
    let mut reused = ActionList::new();
    position.list_legal_actions(&mut reused);
    let token = position.apply_listed(&reused, launch);
    position.list_legal_actions(&mut reused);
    assert_eq!(&reused[..], &at_one[..]);
    let inner = position.apply_listed(&reused, end);
    position.undo(inner);
    position.undo(token);
    assert!(refused(&mut position, &reused, 0).contains(stale));
}

/// Depth alone does not say which state a list was made for: apply one action,
/// take it back, apply another, and the position is at the same depth in a
/// different state. The generation is what tells them apart, and it is not
/// handed out again -- so even the same action applied a second time is a new
/// frame, and a list made for the first is refused. That is stricter than
/// the contents require, deliberately: a stamp names a frame, not a board, and a
/// refusal is always safe.
#[test]
fn a_list_made_for_a_sibling_state_at_the_same_depth_is_refused() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let stale = "another state of this position";

    let mut at_root = ActionList::new();
    position.list_legal_actions(&mut at_root);
    assert!(at_root.len() >= 2, "two different actions are needed");

    let x = position.apply_listed(&at_root, 0);
    let mut under_x = ActionList::new();
    position.list_legal_actions(&mut under_x);
    position.undo(x);

    // A different action: the same depth, a different state.
    let y = position.apply_listed(&at_root, 1);
    assert_eq!(under_x.stamp().unwrap().depth, position.depth());
    assert_ne!(
        under_x.stamp().unwrap().generation,
        position.stamp().generation
    );
    assert!(refused(&mut position, &under_x, 0).contains(stale));
    position.undo(y);

    // The same action again: the same board, but a new frame.
    let x_again = position.apply_listed(&at_root, 0);
    assert_eq!(
        under_x.stamp().unwrap().depth,
        position.depth(),
        "the same depth"
    );
    assert!(refused(&mut position, &under_x, 0).contains(stale));
    let mut fresh = ActionList::new();
    position.list_legal_actions(&mut fresh);
    assert_eq!(
        &fresh[..],
        &under_x[..],
        "and the same actions, in a new list"
    );
    let step = position.apply_listed(&fresh, 0);
    position.undo(step);
    position.undo(x_again);
    assert_eq!(position.to_game_state(), root);
}

#[test]
fn an_index_outside_the_list_is_refused() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let mut list = ActionList::new();
    position.list_legal_actions(&mut list);
    assert!(!list.is_empty());

    for index in [list.len(), list.len() + 1, usize::MAX] {
        let message = refused(&mut position, &list, index);
        assert!(message.contains("out of range"), "index {index}: {message}");
    }
    // The last index in range is not refused.
    let token = position.apply_listed(&list, list.len() - 1);
    position.undo(token);
}

/// A finished game lists nothing -- and an empty list is still stamped, so what
/// refuses an index into it is the range check, not a pretence that it was
/// never filled. The list from before the win is stale while the game is over,
/// and good again once the win is undone.
#[test]
fn a_finished_game_lists_nothing_and_a_list_from_before_the_win_is_stale_there() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, false);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();

    let mut at_root = ActionList::new();
    position.list_legal_actions(&mut at_root);
    let launch = index_of(&at_root, &the_launch(&root, &rules, &board));
    let launched = position.apply_listed(&at_root, launch);

    let mut before_the_win = ActionList::new();
    position.list_legal_actions(&mut before_the_win);
    let fire = index_of(
        &before_the_win,
        &the_fire(&position.to_game_state(), &rules, &board),
    );
    let fired = position.apply_listed(&before_the_win, fire);
    assert_eq!(position.phase(), Phase::GameOver);

    // The list still holds the previous node's actions until it is refilled,
    // which is the case an empty answer has to empty.
    let mut after_the_win = before_the_win.clone();
    assert!(!after_the_win.is_empty());
    position.list_legal_actions(&mut after_the_win);
    assert!(after_the_win.is_empty(), "a finished game lists nothing");
    assert!(after_the_win.stamp().is_some());
    assert!(refused(&mut position, &after_the_win, 0).contains("out of range"));
    assert!(
        refused(&mut position, &before_the_win, fire).contains("another state of this position")
    );

    position.undo(fired);
    let again = position.apply_listed(&before_the_win, fire);
    assert_eq!(position.phase(), Phase::GameOver);
    position.undo(again);
    position.undo(launched);
    assert_eq!(position.to_game_state(), root);
}

// ---- what is not on offer: refused by `apply`, re-proved by a debug build ---------

/// One action of each kind that the position in `state` does not offer, each
/// able to get past every check a trusted apply keeps, with the error the checked
/// apply refuses it with. Built from nothing on the board, so none of them can
/// be on offer.
fn unoffered_actions(state: &GameState) -> Vec<(Action, TurnError)> {
    use crate::abilities::fire::FireOption;
    use crate::abilities::launch::LaunchOption;
    use crate::abilities::sap::SapOption;
    use crate::abilities::swap::SwapOption;
    use crate::abilities::wave::WaveOption;

    let nowhere = (Coord::new(99, 99), Coord::new(98, 99));
    let direction = (1, 0);
    // A real piece of the side to move, so that the structural checks that stay
    // in a trusted apply are passed and it is the membership check that decides.
    let own_piece = state
        .pieces()
        .iter()
        .find(|(_, piece)| piece.side == state.current_side())
        .map(|(&coord, _)| coord)
        .expect("the side to move has a piece");
    vec![
        (
            Action::Move {
                from: own_piece,
                to: nowhere.0,
            },
            TurnError::IllegalDestination,
        ),
        (
            Action::Swap(SwapOption {
                initiator: nowhere.0,
                partner: nowhere.1,
            }),
            TurnError::IllegalSwapOption,
        ),
        (
            Action::Launch {
                option: LaunchOption {
                    pair: nowhere,
                    launched_from: nowhere.0,
                    direction,
                    amplified: false,
                    targets: vec![nowhere.1],
                },
                target: nowhere.1,
            },
            TurnError::OptionNotCurrentlyAvailable,
        ),
        (
            Action::Fire(FireOption {
                pair: nowhere,
                direction,
                amplified: false,
                target: nowhere.1,
            }),
            TurnError::OptionNotCurrentlyAvailable,
        ),
        (
            Action::Wave(WaveOption {
                pair: nowhere,
                direction,
                amplified: false,
                targets: vec![nowhere.1],
            }),
            TurnError::OptionNotCurrentlyAvailable,
        ),
        (
            Action::Sap(SapOption {
                pair: nowhere,
                amplified: false,
                targets: vec![nowhere.1],
            }),
            TurnError::OptionNotCurrentlyAvailable,
        ),
    ]
}

/// `apply` is the checked door, in every build: an action that is not on offer
/// is refused with the error `turn::apply_action` gives for it, through both
/// `apply` and `apply_reporting`, and the position -- its pieces, key, depth, the
/// count of applies made, the journal -- is left exactly as it was.
///
/// This is the one check `apply_listed` skips, so it is also what tells the two
/// doors apart. Without it, switching the checked apply over to the trusted core
/// would change nothing any other test can see: every other action a test offers
/// is legal, and a debug build's re-check would only turn the refusal into a
/// panic for an action nobody offers.
#[test]
fn the_checked_apply_refuses_every_action_that_is_not_on_offer_exactly_as_apply_action_does() {
    let (rules, board) = fixtures();
    let root = launch_then_fire_position(&board, true);
    let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
    let side = root.current_side();

    for (action, error) in unoffered_actions(&root) {
        let kind = kind_name(&action);
        let mut reference = root.clone();
        assert_eq!(
            apply_action(&mut reference, &rules, &board, side, action.clone()).unwrap_err(),
            error,
            "{kind}: the authoritative path"
        );
        assert_eq!(reference, root, "{kind}: and it changed nothing");

        let before = Untouched::of(&position);
        assert_eq!(position.apply(&action).unwrap_err(), error, "{kind}: apply");
        assert_eq!(
            position.apply_reporting(&action).unwrap_err(),
            error,
            "{kind}: apply_reporting"
        );
        assert_eq!(
            Untouched::of(&position),
            before,
            "{kind}: a refusal changes nothing"
        );
    }
}

/// The skipped checks are not removed from a debug build: `confirm` runs them
/// and panics if one fails. Nothing can hand the trusted apply an action that is
/// not on offer through `apply_listed` -- that is the point of the stamp -- so
/// the only way to see the re-check do its job is to call the transition core
/// directly with one that is not on offer, for each of the six kinds that have
/// such a check.
#[cfg(debug_assertions)]
#[test]
fn a_debug_build_re_runs_every_check_a_listed_apply_skips() {
    use crate::mutation::NoRecorder;
    use crate::turn::apply_action_core;

    let (rules, board) = fixtures();
    let state = launch_then_fire_position(&board, true);
    let side = state.current_side();
    let forged = unoffered_actions(&state);
    assert_eq!(
        forged.iter().map(|(a, _)| kind_name(a)).collect::<Vec<_>>(),
        ["Move", "Swap", "Launch", "Fire", "Wave", "Sap"]
    );

    for (action, error) in forged {
        let kind = kind_name(&action);

        // Checked, it is refused, and nothing changes.
        let mut checked = state.clone();
        assert_eq!(
            apply_action_core::<_, true>(
                &mut checked,
                &rules,
                &board,
                side,
                &action,
                &mut NoRecorder
            ),
            Err(error),
            "{kind}: the checked path"
        );
        assert_eq!(checked, state, "{kind}: a refusal changes nothing");

        // Trusted, a debug build notices -- before anything has changed.
        let mut trusted = state.clone();
        let attempt = catch_unwind(AssertUnwindSafe(|| {
            apply_action_core::<_, false>(
                &mut trusted,
                &rules,
                &board,
                side,
                &action,
                &mut NoRecorder,
            )
        }));
        let message = message_of(
            attempt.expect_err("a debug build must not apply an action that is not on offer"),
        );
        assert!(
            message.contains("a listed action failed the check")
                && message.contains(&format!("{error:?}")),
            "{kind}: the panic should say which check failed, but said: {message}"
        );
        assert_eq!(
            trusted, state,
            "{kind}: the re-check fires before any change"
        );
    }
}
