//! The list a search applies actions from without checking them again.
//!
//! [`SearchPosition::apply`](super::SearchPosition::apply) validates every
//! action it is given, as `turn::apply_action` does, by re-running the option
//! enumerators for the action's kind. That is the right door for an action from
//! anywhere else, and the wrong cost for a search, whose every action was
//! enumerated by the same position a moment before. An [`ActionList`] is how
//! that moment is remembered: it is filled only by
//! [`SearchPosition::list_legal_actions`](super::SearchPosition::list_legal_actions),
//! which stamps it with exactly which state of exactly which position it
//! listed, and [`SearchPosition::apply_listed`](super::SearchPosition::apply_listed)
//! applies from it only while the position is still in that state.
//!
//! The guarantee is a property of this module's types, not of anyone's care:
//! the fields are private to it, the list derefs to a read-only slice, and the
//! only operation that changes what it holds -- `refill` -- clears the stamp
//! first and sets it last, so no moment exists at which the actions and the
//! stamp disagree. Code elsewhere in the engine, its parent module included,
//! cannot make a list say something the position did not.

use std::ops::Deref;

use crate::turn::Action;

/// Names one exact state of one position: which `SearchPosition` (its lineage,
/// unique to it for the life of the process), how many applies are outstanding,
/// and the generation of the most recent of them -- or `0` for the root.
///
/// That is enough to identify the state, not merely to detect change. A
/// generation is handed out once and never again, so a frame with a given
/// generation was pushed by one particular apply; while it is the top frame the
/// position is, by the exact-undo contract, in the state that apply left it in,
/// whatever was applied and undone above it in between. The depth is
/// redundant -- the generation already says it -- and is kept so a refusal can
/// say what changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stamp {
    pub(super) lineage: u64,
    pub(super) depth: usize,
    pub(super) generation: u64,
}

/// Every legal action of one position, listed by that position, and good for
/// applying with [`apply_listed`](super::SearchPosition::apply_listed) for as
/// long as the position stays in the state it was listed in.
///
/// It holds exactly what [`legal_actions_into`](super::SearchPosition::legal_actions_into)
/// would write -- the engine's canonical list, ascending by `Action`'s `Ord`
/// -- and reads like a slice (`list[i]`, `list.len()`, `list.iter()`), but it
/// cannot be written to, built from actions of the caller's own, or reordered:
/// indexes into it are what a search keeps (to order its moves it sorts indexes,
/// not the list), and what `apply_listed` takes.
///
/// Applying from a list that is not the position's current one panics, in every
/// build -- like [`undo`](super::SearchPosition::undo) with the wrong token --
/// rather than quietly applying an action the position never offered. A list
/// goes stale when the position changes and good again when it changes back:
/// listing, applying one action and undoing it leaves the same list valid for
/// the next.
///
/// Reuse one list per ply, as a search reuses its buffers: filling replaces
/// whatever it held and keeps its storage.
///
/// ```
/// use amalgam_engine::{
///     ActionList, Board, Coord, GameState, Piece, PieceKind, Rules, SearchPosition, Side,
/// };
///
/// let rules = Rules::standard();
/// let board = Board::standard();
/// let mut root = GameState::from_position(&board, std::iter::empty(), Side::Square).unwrap();
/// root.editor_set_piece(Coord::new(0, 0), Piece::new(PieceKind::Amalgam, Side::Square));
/// root.editor_set_piece(Coord::new(2, 0), Piece::new(PieceKind::Amalgam, Side::Circle));
/// let mut position = SearchPosition::new(&root, &rules, &board).unwrap();
///
/// // One list per ply, refilled at every node: it reads like a slice.
/// let mut list = ActionList::new();
/// position.list_legal_actions(&mut list);
/// assert!(!list.is_empty());
///
/// // Apply by index, and take it back. The list is stale while the position
/// // is one apply further on, and good again once it is back.
/// let token = position.apply_listed(&list, 0);
/// position.undo(token);
/// let token = position.apply_listed(&list, list.len() - 1);
/// position.undo(token);
/// assert_eq!(position.to_game_state(), root);
/// ```
#[derive(Debug, Clone, Default)]
pub struct ActionList {
    actions: Vec<Action>,
    /// `None` until the list is filled, and again for the moment a fill is in
    /// progress.
    stamp: Option<Stamp>,
}

impl ActionList {
    /// An empty list that has not been filled, and so cannot be applied from.
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the contents with what `fill` writes, then stamp them with the
    /// state they were listed in. The stamp is cleared before `fill` runs and
    /// set after it returns, so a fill that panics leaves a list that refuses
    /// every apply, never one that is half old and half new but still stamped.
    pub(super) fn refill(&mut self, stamp: Stamp, fill: impl FnOnce(&mut Vec<Action>)) {
        self.stamp = None;
        fill(&mut self.actions);
        self.stamp = Some(stamp);
    }

    /// The state this list was made for; `None` if it never was.
    pub(super) fn stamp(&self) -> Option<Stamp> {
        self.stamp
    }
}

impl Deref for ActionList {
    type Target = [Action];

    fn deref(&self) -> &[Action] {
        &self.actions
    }
}

impl<'a> IntoIterator for &'a ActionList {
    type Item = &'a Action;
    type IntoIter = std::slice::Iter<'a, Action>;

    fn into_iter(self) -> Self::IntoIter {
        self.actions.iter()
    }
}

#[cfg(test)]
mod tests {
    //! What only this module can show: the list's own two fields stay in step,
    //! whatever happens to a fill. Everything about using a list *with* a
    //! position is in `listed_tests`.
    use super::*;
    use crate::board::Board;
    use crate::rules::Rules;
    use crate::search_position::SearchPosition;
    use crate::test_support::launch_then_fire_position;
    use crate::turn::legal_actions;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    /// More than any list here holds, and not a size a `Vec` grown by pushing
    /// from empty ever has (those are 4, 8, 16, ...), so a buffer that still
    /// has this capacity was never regrown.
    const RESERVED: usize = 1_000;

    fn stamp(lineage: u64) -> Stamp {
        Stamp {
            lineage,
            depth: 0,
            generation: 0,
        }
    }

    #[test]
    fn a_new_list_is_empty_and_has_never_been_filled() {
        for list in [ActionList::new(), ActionList::default()] {
            assert!(list.is_empty());
            assert_eq!(list.len(), 0);
            assert_eq!(list.stamp(), None);
            assert_eq!(list.iter().count(), 0);
        }
    }

    #[test]
    fn refilling_replaces_the_contents_and_keeps_the_storage() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let root = launch_then_fire_position(&board, true);
        let position = SearchPosition::new(&root, &rules, &board).unwrap();
        let expected = legal_actions(&root, &rules, &board, root.current_side());
        assert!(
            !expected.contains(&Action::EndTurn),
            "EndTurn is illegal at the start of a turn, so it can only get into the list by leaking"
        );

        // Storage reserved well past what the list needs, its address and size
        // taken before the first fill: only a list that was never regrown can
        // still hold this capacity, whatever an allocator does with addresses.
        let mut list = ActionList {
            actions: Vec::with_capacity(RESERVED),
            stamp: None,
        };
        list.actions
            .extend([Action::EndTurn, Action::EndTurn, Action::EndTurn]);
        let (pointer, capacity) = (list.actions.as_ptr(), list.actions.capacity());
        assert!(capacity >= RESERVED && capacity > expected.len());

        for _ in 0..2 {
            position.list_legal_actions(&mut list);
            assert_eq!(&list[..], &expected[..], "replaced, not appended to");
            assert!(list.stamp().is_some());
            assert_eq!(
                (list.actions.as_ptr(), list.actions.capacity()),
                (pointer, capacity),
                "filling a big enough list must use its storage, not replace it"
            );
        }
    }

    /// The stamp is cleared before a fill and set after it, so there is no
    /// moment, a panicking fill included, at which the actions and the stamp
    /// disagree. A list whose fill panicked holds a half-written answer; what
    /// matters is that nothing will apply from it.
    #[test]
    fn a_fill_that_panics_leaves_a_list_that_refuses_every_apply() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let root = launch_then_fire_position(&board, true);
        let mut position = SearchPosition::new(&root, &rules, &board).unwrap();

        let mut list = ActionList::new();
        list.refill(stamp(1), |actions| actions.push(Action::EndTurn));
        assert_eq!(list.stamp(), Some(stamp(1)));

        let attempt = catch_unwind(AssertUnwindSafe(|| {
            list.refill(stamp(2), |actions| {
                actions.clear();
                actions.push(Action::EndTurn);
                panic!("the fill failed half way");
            });
        }));
        assert!(attempt.is_err());
        assert_eq!(
            list.stamp(),
            None,
            "a fill that did not finish must not leave the old stamp -- or the new one -- on it"
        );

        let attempt = catch_unwind(AssertUnwindSafe(|| position.apply_listed(&list, 0)));
        let payload = attempt.expect_err("a half-filled list must not be applied from");
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        assert!(message.contains("never been filled"), "{message}");
        assert_eq!(position.depth(), 0);
    }

    #[test]
    fn a_clone_is_the_same_listing_and_a_new_fill_does_not_reach_back_into_it() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let root = launch_then_fire_position(&board, true);
        let position = SearchPosition::new(&root, &rules, &board).unwrap();

        let mut list = ActionList::new();
        position.list_legal_actions(&mut list);
        let copy = list.clone();
        assert_eq!(copy.stamp(), list.stamp());
        assert_eq!(&copy[..], &list[..]);

        list.refill(stamp(9), |actions| actions.clear());
        assert_eq!(list.stamp(), Some(stamp(9)));
        assert!(list.is_empty());
        assert!(!copy.is_empty(), "the copy keeps what it was made with");
        assert_ne!(copy.stamp(), list.stamp());
    }

    #[test]
    fn a_list_reads_like_a_slice_and_iterates_by_reference() {
        let (rules, board) = (Rules::standard(), Board::standard());
        let root = launch_then_fire_position(&board, true);
        let position = SearchPosition::new(&root, &rules, &board).unwrap();
        let expected = legal_actions(&root, &rules, &board, root.current_side());

        let mut list = ActionList::new();
        position.list_legal_actions(&mut list);
        assert_eq!(list.len(), expected.len());
        assert_eq!(list[0], expected[0]);
        assert_eq!(list.first(), expected.first());
        assert_eq!(list.last(), expected.last());
        assert_eq!(list.get(expected.len()), None);
        assert_eq!(list.iter().cloned().collect::<Vec<_>>(), expected);
        let mut by_reference = Vec::new();
        for action in &list {
            by_reference.push(action.clone());
        }
        assert_eq!(by_reference, expected);
    }
}
