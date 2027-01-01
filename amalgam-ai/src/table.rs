//! The transposition table: what a search remembers about positions it has
//! already searched (plan Section 14).
//!
//! # What an entry says
//!
//! About one position, named by its [`SearchKey`] and searched with some
//! number of completed turns left: its value from the root side's point of
//! view, or a bound on it.
//!
//! It settles only a node with **exactly** that many turns left. What a deeper
//! search found is a different value, and a search must answer the same with a
//! table as without.
//!
//! No entry holds the action that did best, which tables often keep to order
//! moves by. Measured at depths 4 to 6, trying it first visited 5% to 7% more
//! positions than killers and history alone, and trying it after the killers
//! made no difference.
//!
//! A result counts its distance in atomic actions and a turn takes one to three
//! of them, so one position can lie at different distances from the root by
//! different paths. A slot therefore counts a result from its own position, and
//! the table's `get` and `put` restate it for the node that reads or writes.
//!
//! # What makes that sound
//!
//! A table lives for one search call. Everything a value depends on besides the
//! position and the turns left is therefore fixed while it exists: the rules
//! and the board, which the searched position borrows, so nothing can change
//! them; the evaluator; and the root side. A table kept from one call to the
//! next would have to be scoped by all of those, and `Rules::id` is not enough
//! to identify the rules there: a caller can change a rule and keep the id.
//!
//! It also assumes that a position is worth the same however it was reached.
//! The engine has no repetition rule, so that holds; a rule that ended or drew a
//! game on repetition would break it.
//!
//! A key is 64 bits, and two positions with one key are taken for one, which is
//! the ordinary and very small risk of a hashed table.
//!
//! # Size and replacement
//!
//! A key picks one slot, and a new entry takes it whatever it holds. The slots
//! are allocated at the first store and double as they fill, up to the
//! configured [`TableSize`], so a small search does not pay for a large table.
//! All of this depends only on what is stored and in what order, so a search
//! stays a function of its inputs.

use amalgam_engine::SearchKey;

use crate::score::Score;

/// The most a search's transposition table may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableSize {
    /// No table.
    Off,
    /// At most `2^n` entries of 16 bytes each. An `n` above
    /// [`TableSize::MAX_LOG2`] is taken as that.
    Log2(u8),
}

impl TableSize {
    /// The largest table there is: `2^28` entries, 4 GiB.
    pub const MAX_LOG2: u8 = 28;
}

impl Default for TableSize {
    /// `2^18` entries, 4 MiB when full. At depths 5 and 6 a table four times
    /// that size visited under 1% fewer positions.
    fn default() -> Self {
        TableSize::Log2(18)
    }
}

/// How a stored score stands to the position's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bound {
    /// It is the value.
    Exact,
    /// The value is at least this.
    Lower,
    /// The value is at most this.
    Upper,
}

/// What is known about one position, with any result counted from the root of
/// the search that is reading or writing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Record {
    /// Completed turns left when the position was searched: at least one.
    pub(crate) turns: u32,
    pub(crate) bound: Bound,
    pub(crate) score: Score,
}

impl Record {
    /// The value this gives a node with `turns` turns left and the window
    /// `alpha` to `beta`, if it settles one: the value itself, or a bound that
    /// falls outside the window.
    pub(crate) fn settles(&self, turns: u32, alpha: Score, beta: Score) -> Option<Score> {
        let settled = self.turns == turns
            && match self.bound {
                Bound::Exact => true,
                Bound::Lower => self.score >= beta,
                Bound::Upper => self.score <= alpha,
            };
        settled.then_some(self.score)
    }
}

/// A [`Record`] as the table holds it.
#[derive(Debug, Clone, Copy)]
struct Slot {
    key: u64,
    /// Counted from the slot's position: see [`Score::to_node`].
    score: Score,
    /// Zero in an empty slot.
    turns: u8,
    bound: Bound,
}

const EMPTY: Slot = Slot {
    key: 0,
    score: Score::ZERO,
    turns: 0,
    bound: Bound::Exact,
};

/// Slots allocated at the first store, if the table may be that large.
const FIRST_SLOTS: usize = 1 << 8;

pub(crate) struct Table {
    /// A power of two of them, or none before the first store.
    slots: Vec<Slot>,
    /// The most slots it may have: a power of two, or zero when off.
    capacity: usize,
    filled: usize,
}

impl Table {
    pub(crate) fn new(size: TableSize) -> Self {
        let capacity = match size {
            TableSize::Off => 0,
            TableSize::Log2(n) => 1 << n.min(TableSize::MAX_LOG2),
        };
        Table {
            slots: Vec::new(),
            capacity,
            filled: 0,
        }
    }

    pub(crate) fn is_on(&self) -> bool {
        self.capacity != 0
    }

    /// What is held about `key`, read by a node `ply` atomic actions from the
    /// root.
    pub(crate) fn get(&self, key: SearchKey, ply: u32) -> Option<Record> {
        if self.slots.is_empty() {
            return None;
        }
        let slot = &self.slots[self.index(key.as_u64())];
        (slot.turns != 0 && slot.key == key.as_u64()).then(|| Record {
            turns: u32::from(slot.turns),
            bound: slot.bound,
            score: slot.score.to_root(ply),
        })
    }

    /// Hold `record` about `key`, written by a node `ply` atomic actions from
    /// the root. False if it was not stored: the table is off, or the search
    /// was deeper than a slot can say.
    pub(crate) fn put(&mut self, key: SearchKey, ply: u32, record: Record) -> bool {
        debug_assert!(record.turns > 0, "a horizon leaf is not stored");
        let Ok(turns) = u8::try_from(record.turns) else {
            return false;
        };
        if self.capacity == 0 {
            return false;
        }
        if self.slots.is_empty() {
            self.slots = vec![EMPTY; FIRST_SLOTS.min(self.capacity)];
        } else if 2 * self.filled >= self.slots.len() && self.slots.len() < self.capacity {
            self.grow();
        }
        let index = self.index(key.as_u64());
        self.filled += usize::from(self.slots[index].turns == 0);
        self.slots[index] = Slot {
            key: key.as_u64(),
            score: record.score.to_node(ply),
            turns,
            bound: record.bound,
        };
        true
    }

    fn index(&self, key: u64) -> usize {
        key as usize & (self.slots.len() - 1)
    }

    /// Twice the slots. An entry's new place is its old one, or that plus the
    /// old length, by one more bit of its key, so none displaces another.
    fn grow(&mut self) {
        let mut wider = vec![EMPTY; 2 * self.slots.len()];
        for slot in self.slots.iter().filter(|slot| slot.turns != 0) {
            let index = slot.key as usize & (wider.len() - 1);
            wider[index] = *slot;
        }
        self.slots = wider;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use amalgam_engine::{Action, Board, Rules, SearchPosition};
    use amalgam_scenarios::load_named;

    use super::*;
    use crate::score::Evaluation;

    /// `count` different keys: those of positions two actions into the opening.
    fn keys(count: usize) -> Vec<SearchKey> {
        let (rules, board) = (Rules::standard(), Board::standard());
        let start = load_named("standard")
            .expect("there is a standard scenario")
            .to_game_state_with_rules(&board, &rules)
            .expect("it is a valid position");
        let mut position = SearchPosition::new(&start, &rules, &board).expect("being played");
        let (mut seen, mut keys) = (HashSet::new(), Vec::new());
        let (mut first, mut second): (Vec<Action>, Vec<Action>) = (Vec::new(), Vec::new());
        position.legal_actions_into(&mut first);
        for action in &first {
            let token = position.apply(action).expect("a listed action");
            position.legal_actions_into(&mut second);
            for reply in &second {
                let reply_token = position.apply(reply).expect("a listed action");
                if keys.len() < count && seen.insert(position.key()) {
                    keys.push(position.key());
                }
                position.undo(reply_token);
            }
            position.undo(token);
            if keys.len() == count {
                return keys;
            }
        }
        panic!("fewer than {count} positions two actions into the opening");
    }

    fn record(turns: u32, bound: Bound, score: Score) -> Record {
        Record {
            turns,
            bound,
            score,
        }
    }

    fn any_record() -> Record {
        record(1, Bound::Exact, Score::ZERO)
    }

    #[test]
    fn a_slot_is_sixteen_bytes() {
        assert_eq!(std::mem::size_of::<Slot>(), 16);
    }

    #[test]
    fn what_is_stored_is_read_back_by_its_key_from_any_distance() {
        let keys = keys(2);
        let mut table = Table::new(TableSize::default());
        assert_eq!(table.get(keys[0], 3), None);

        let stored = record(2, Bound::Lower, Score::win_in(9));
        assert!(table.put(keys[0], 5, stored));
        assert_eq!(table.get(keys[0], 5), Some(stored));
        // Four actions past the position: seven from a root three before it.
        assert_eq!(
            table.get(keys[0], 3),
            Some(record(2, Bound::Lower, Score::win_in(7)))
        );
        assert_eq!(table.get(keys[1], 3), None);

        // The same position again replaces what was there.
        assert!(table.put(keys[0], 1, record(4, Bound::Upper, Score::loss_in(3))));
        assert_eq!(
            table.get(keys[0], 6),
            Some(record(4, Bound::Upper, Score::loss_in(8)))
        );
    }

    #[test]
    fn a_search_too_deep_to_label_is_not_stored() {
        let key = keys(1)[0];
        let mut table = Table::new(TableSize::default());
        assert!(!table.put(key, 1, record(256, Bound::Exact, Score::ZERO)));
        assert_eq!(table.get(key, 1), None);
        assert!(table.put(key, 1, record(255, Bound::Exact, Score::ZERO)));
        assert_eq!(table.get(key, 1).map(|found| found.turns), Some(255));
    }

    #[test]
    fn a_value_settles_only_a_node_with_its_turns_left_and_a_window_it_decides() {
        let points = |value| Score::from(Evaluation::clamped(value));
        for (bound, alpha, beta, settles) in [
            (Bound::Exact, -50, 50, true),
            (Bound::Exact, 20, 30, true),
            // At least 10: enough to reach a beta of 10, not one of 11.
            (Bound::Lower, 0, 10, true),
            (Bound::Lower, 0, 11, false),
            // At most 10: enough to fail an alpha of 10, not one of 9.
            (Bound::Upper, 10, 20, true),
            (Bound::Upper, 9, 20, false),
        ] {
            let held = record(2, bound, points(10));
            assert_eq!(
                held.settles(2, points(alpha), points(beta)),
                settles.then_some(points(10)),
                "{bound:?} in {alpha} to {beta}"
            );
            for turns in [1, 3] {
                assert_eq!(held.settles(turns, points(alpha), points(beta)), None);
            }
        }
    }

    #[test]
    fn a_table_that_is_off_remembers_nothing() {
        let key = keys(1)[0];
        let mut table = Table::new(TableSize::Off);
        assert!(!table.is_on());
        assert!(!table.put(key, 1, any_record()));
        assert_eq!(table.get(key, 1), None);
    }

    #[test]
    fn a_new_entry_takes_the_slot_from_whatever_holds_it() {
        let keys = keys(2);
        let mut table = Table::new(TableSize::Log2(0));
        assert!(table.put(keys[0], 1, any_record()));
        assert!(table.put(keys[1], 1, any_record()));
        assert_eq!(table.get(keys[0], 1), None);
        assert_eq!(table.get(keys[1], 1), Some(any_record()));
        assert_eq!(table.slots.len(), 1);
    }

    #[test]
    fn a_table_grows_as_it_fills_up_to_its_size_and_loses_nothing_by_growing() {
        let keys = keys(2000);
        let held = |table: &Table| -> Vec<SearchKey> {
            keys.iter()
                .copied()
                .filter(|&key| table.get(key, 1).is_some())
                .collect()
        };

        let mut table = Table::new(TableSize::Log2(10));
        let mut sizes = Vec::new();
        for &key in &keys {
            table.put(key, 1, any_record());
            if sizes.last() != Some(&table.slots.len()) {
                sizes.push(table.slots.len());
            }
        }
        assert_eq!(sizes, [256, 512, 1024]);
        let occupied = table.slots.iter().filter(|slot| slot.turns != 0).count();
        assert_eq!(table.filled, occupied);

        let mut table = Table::new(TableSize::Log2(12));
        for &key in &keys[..100] {
            table.put(key, 1, any_record());
        }
        let (before, len) = (held(&table), table.slots.len());
        assert!(before.len() > 70, "{}", before.len());
        table.grow();
        assert_eq!(table.slots.len(), 2 * len);
        assert_eq!(held(&table), before);
    }

    #[test]
    fn a_size_past_the_largest_is_the_largest() {
        let largest = 1 << TableSize::MAX_LOG2;
        assert_eq!(Table::new(TableSize::Log2(u8::MAX)).capacity, largest);
    }
}
