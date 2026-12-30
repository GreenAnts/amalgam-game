//! Which of a node's actions the search tries next (plan Section 13).
//!
//! Alpha-beta leaves out most when the action that cuts off is tried first.
//! Nothing here judges a position or knows a rule: it remembers which actions
//! have cut off the search elsewhere in the same tree, and tries them early.
//!
//! * **Killers**: the last two actions to cut off at the same atomic ply. A
//!   reply that refutes one move often refutes its siblings too.
//! * **History**: a score for each action (by [`history_key`]), raised by the
//!   square of the turns left each time it cuts off anywhere in the tree.
//!
//! A node's order is its killers, then its other actions by history score, and
//! the engine's order among equals. A node may also be given one action to try
//! before all of these (iterative deepening does that at the root). What is
//! learned is kept from one walk of an iterative search to the next and dropped
//! when the call returns, so a search stays a function of its inputs.

use std::collections::HashMap;
use std::mem::{discriminant, Discriminant};

use amalgam_engine::{Action, Coord};

/// What history remembers an action as: its kind and two squares that identify
/// it. Two actions with one key (two Waves of one pair, say) share a score, which
/// can only change the order they are tried in.
type HistoryKey = (Discriminant<Action>, Coord, Coord);

fn history_key(action: &Action) -> HistoryKey {
    let (a, b) = match action {
        Action::Move { from, to } => (*from, *to),
        Action::Swap(swap) => (swap.initiator, swap.partner),
        Action::Launch { option, target } => (option.launched_from, *target),
        Action::Fire(fire) => (fire.pair.0, fire.target),
        Action::Wave(wave) => wave.pair,
        Action::Sap(sap) => sap.pair,
        Action::EndTurn => (Coord::new(0, 0), Coord::new(0, 0)),
    };
    (discriminant(action), a, b)
}

/// What one search has learned from its cutoffs.
#[derive(Default)]
pub(crate) struct Memory {
    /// For each atomic ply, the two latest actions to cut off there, newest
    /// first.
    killers: Vec<[Option<Action>; 2]>,
    history: HashMap<HistoryKey, u32>,
}

impl Memory {
    /// Note that `action` cut off a node at `ply` with `remaining` turns left.
    pub(crate) fn note_cutoff(&mut self, ply: usize, action: &Action, remaining: u32) {
        if self.killers.len() <= ply {
            self.killers.resize_with(ply + 1, Default::default);
        }
        let killers = &mut self.killers[ply];
        if killers[0].as_ref() != Some(action) {
            killers[1] = killers[0].replace(action.clone());
        }
        let score = self.history.entry(history_key(action)).or_insert(0);
        *score = score.saturating_add(remaining.saturating_mul(remaining));
    }

    fn history_score(&self, action: &Action) -> u32 {
        self.history.get(&history_key(action)).copied().unwrap_or(0)
    }
}

/// One node's actions, handed out as indices into its list, which is itself
/// never reordered (`apply_listed` takes an index into it).
///
/// Nothing is scored until the killers have failed to cut off, and nothing is
/// sorted, so a node that cuts off early pays for neither. A picker's buffer is
/// reused by the other nodes at its ply.
#[derive(Default)]
pub(crate) struct Picker {
    /// False to hand the actions out in the list's order.
    ranked: bool,
    /// An index to hand out before all others, and whether it still has to be.
    first: Option<usize>,
    first_pending: bool,
    /// The killers this node offers, as indices into its list.
    killers: [Option<usize>; 2],
    /// Killer slots looked at so far; unranked, the next index to hand out.
    cursor: usize,
    scored: bool,
    /// The other actions still to hand out, as (history score, index), in the
    /// list's order.
    rest: Vec<(u32, usize)>,
}

impl Picker {
    /// Start on a node's `actions`: `first`, if given (an index into them), then
    /// the others. With no `ranking` they come in the engine's order; otherwise
    /// ordered by what `Memory` knows about the given ply.
    pub(crate) fn start(
        &mut self,
        actions: &[Action],
        ranking: Option<(&Memory, usize)>,
        first: Option<usize>,
    ) {
        self.ranked = ranking.is_some();
        self.first = first;
        self.first_pending = first.is_some();
        self.killers = [None; 2];
        self.cursor = 0;
        self.scored = false;
        self.rest.clear();
        let Some((memory, ply)) = ranking else { return };
        let Some(killers) = memory.killers.get(ply) else {
            return;
        };
        for (slot, killer) in self.killers.iter_mut().zip(killers) {
            *slot = killer
                .as_ref()
                .and_then(|killer| actions.iter().position(|action| action == killer))
                .filter(|&index| Some(index) != first);
        }
    }

    /// The index of the next action to try, or `None` when every one has been.
    /// `actions` must be the list `start` was given.
    pub(crate) fn next(&mut self, actions: &[Action], memory: &Memory) -> Option<usize> {
        if self.first_pending {
            self.first_pending = false;
            return self.first;
        }
        if !self.ranked {
            if self.first == Some(self.cursor) {
                self.cursor += 1;
            }
            let index = self.cursor;
            self.cursor += 1;
            return (index < actions.len()).then_some(index);
        }
        while self.cursor < self.killers.len() {
            let killer = self.killers[self.cursor];
            self.cursor += 1;
            if killer.is_some() {
                return killer;
            }
        }
        if !self.scored {
            self.scored = true;
            let (killers, first) = (self.killers, self.first);
            self.rest.extend(
                actions
                    .iter()
                    .enumerate()
                    .filter(|&(index, _)| Some(index) != first && !killers.contains(&Some(index)))
                    .map(|(index, action)| (memory.history_score(action), index)),
            );
        }
        // The highest score, and the first listed among equals.
        let mut best = 0;
        for at in 1..self.rest.len() {
            if self.rest[at].0 > self.rest[best].0 {
                best = at;
            }
        }
        (!self.rest.is_empty()).then(|| self.rest.remove(best).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step along the x axis, told apart from the others by where it starts.
    fn step(n: i32) -> Action {
        Action::Move {
            from: Coord::new(n, 0),
            to: Coord::new(n, 1),
        }
    }

    fn handed_out(actions: &[Action], ranking: Option<(&Memory, usize)>) -> Vec<usize> {
        handed_out_after(actions, ranking, None)
    }

    fn handed_out_after(
        actions: &[Action],
        ranking: Option<(&Memory, usize)>,
        first: Option<usize>,
    ) -> Vec<usize> {
        let nothing = Memory::default();
        let memory = ranking.map_or(&nothing, |(memory, _)| memory);
        let mut picker = Picker::default();
        picker.start(actions, ranking, first);
        std::iter::from_fn(|| picker.next(actions, memory)).collect()
    }

    #[test]
    fn with_no_ranking_or_nothing_learned_the_order_is_the_lists() {
        let actions: Vec<Action> = (0..4).map(step).collect();
        let mut memory = Memory::default();
        assert_eq!(handed_out(&actions, None), [0, 1, 2, 3]);
        assert_eq!(handed_out(&actions, Some((&memory, 1))), [0, 1, 2, 3]);
        memory.note_cutoff(1, &step(3), 2);
        assert_eq!(handed_out(&actions, None), [0, 1, 2, 3]);
        assert_eq!(handed_out(&[], Some((&memory, 1))), [] as [usize; 0]);
    }

    #[test]
    fn killers_come_first_then_history_then_the_lists_order() {
        let actions: Vec<Action> = (0..6).map(step).collect();
        let mut memory = Memory::default();
        // Two cutoffs at ply 1 make its killers, the newer first.
        memory.note_cutoff(1, &step(2), 3);
        memory.note_cutoff(1, &step(4), 1);
        // A cutoff at another ply only raises a history score.
        memory.note_cutoff(2, &step(5), 2);
        assert_eq!(handed_out(&actions, Some((&memory, 1))), [4, 2, 5, 0, 1, 3]);
        // Ply 3 has no killers: scores 9, 4 and 1, then the unscored.
        assert_eq!(handed_out(&actions, Some((&memory, 3))), [2, 5, 4, 0, 1, 3]);
    }

    #[test]
    fn a_killer_is_kept_once_and_skipped_where_it_is_not_offered() {
        let mut memory = Memory::default();
        memory.note_cutoff(1, &step(1), 1);
        memory.note_cutoff(1, &step(9), 1);
        memory.note_cutoff(1, &step(9), 1);
        // Step 9 is not on offer here; step 1 is still the other killer.
        let actions = [step(0), step(1), step(2)];
        assert_eq!(handed_out(&actions, Some((&memory, 1))), [1, 0, 2]);
        // Cutting off again with the older killer brings it to the front, once.
        memory.note_cutoff(1, &step(1), 1);
        let actions = [step(0), step(9), step(1)];
        assert_eq!(handed_out(&actions, Some((&memory, 1))), [2, 1, 0]);
    }

    #[test]
    fn a_first_action_comes_before_everything_and_only_once() {
        let actions: Vec<Action> = (0..4).map(step).collect();
        for first in 0..4 {
            let mut expected = vec![first];
            expected.extend((0..4).filter(|&index| index != first));
            assert_eq!(handed_out_after(&actions, None, Some(first)), expected);
        }
        // Also when it is a killer, or has the best history.
        let mut memory = Memory::default();
        memory.note_cutoff(1, &step(1), 1);
        memory.note_cutoff(1, &step(3), 2);
        let ranked = |ply, first| handed_out_after(&actions, Some((&memory, ply)), Some(first));
        assert_eq!(ranked(1, 3), [3, 1, 0, 2]);
        assert_eq!(ranked(1, 1), [1, 3, 0, 2]);
        assert_eq!(ranked(1, 2), [2, 3, 1, 0]);
        assert_eq!(ranked(2, 3), [3, 1, 0, 2]);
    }

    #[test]
    fn every_action_is_handed_out_exactly_once() {
        let actions: Vec<Action> = (0..40)
            .map(step)
            .chain([Action::EndTurn])
            .collect::<Vec<_>>();
        let mut memory = Memory::default();
        for n in 0..200 {
            let at = (n * 7 + n / 3) % actions.len();
            memory.note_cutoff(at % 3, &actions[at], 1 + (at as u32 % 2));
        }
        for ply in 0..4 {
            for first in [None, Some(0), Some(17), Some(actions.len() - 1)] {
                let mut order = handed_out_after(&actions, Some((&memory, ply)), first);
                order.sort_unstable();
                assert_eq!(order, (0..actions.len()).collect::<Vec<_>>(), "ply {ply}");
            }
        }
    }
}
