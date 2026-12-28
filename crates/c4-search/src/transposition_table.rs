//! What the search remembers about positions.
//!
//! Many orders of moves lead to the same position, which is called a transposition. With
//! this table, the search doesn't have to start over each time.

use c4_core::{Column, Position};

use crate::value::Value;

/// What an [`Entry`]'s value says about the true value of the position.
///
/// The search stops trying moves once the opponent would not allow the position
/// anyway. Say that the opponent can hold the side to move to 40 by playing differently
/// earlier, and that a move here is worth 50. The other moves are skipped, so the entry
/// says "at least 50".
///
/// That can be enough the next time. If the opponent can then hold the side to 45, the
/// position is too good to be allowed, whatever its true value is. If only to 70, it has
/// to be searched again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    /// The value is right.
    Equal,
    /// The true value is this or higher, since some moves were not tried.
    AtLeast,
    /// The true value is this or lower, since no move was good enough to be
    /// searched exactly.
    AtMost,
}

/// What a search found out about a position.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    /// The value for the side to move, as `bound` says.
    pub(crate) value: Value,
    pub(crate) bound: Bound,
    /// How many plies the search looked ahead.
    pub(crate) depth: u8,
    /// The best move found.
    pub(crate) best: Column,
}

impl Entry {
    /// Whether this makes it unnecessary to search the position `depth` plies ahead
    /// for a value between `alpha` and `beta`.
    #[inline]
    pub(crate) fn answers(&self, depth: u8, alpha: Value, beta: Value) -> bool {
        // A proven result stays true however far a search looks.
        let is_deep_enough = self.depth >= depth || self.value.is_decided();
        is_deep_enough
            && match self.bound {
                Bound::Equal => true,
                Bound::AtLeast => self.value >= beta,
                Bound::AtMost => self.value <= alpha,
            }
    }
}

/// Remembers one [`Entry`] for each of many positions, in a fixed amount of memory.
///
/// Every position has one slot that it can be in, which it shares with many others.
/// The latest one stays: it is close to what the search looks at next.
pub(crate) struct TranspositionTable {
    /// Its length is a power of two.
    slots: Vec<Option<Slot>>,
}

#[derive(Clone, Copy)]
struct Slot {
    /// The [`Position::key`], so that no position is taken for another.
    key: u64,
    entry: Entry,
}

impl TranspositionTable {
    /// An empty table with 2 to the power of `log2_len` slots, of 16 bytes each.
    pub(crate) fn new(log2_len: u32) -> Self {
        Self {
            slots: vec![None; 1 << log2_len],
        }
    }

    /// Empties all slots.
    pub(crate) fn clear(&mut self) {
        self.slots.fill(None);
    }

    /// What is known about `position`.
    #[inline]
    pub(crate) fn get(&self, position: &Position) -> Option<Entry> {
        let key = position.key();
        let slot = self.slots[self.index(key)]?;
        (slot.key == key).then_some(slot.entry)
    }

    /// Remembers `entry` for `position`.
    #[inline]
    pub(crate) fn insert(&mut self, position: &Position, entry: Entry) {
        let key = position.key();
        let index = self.index(key);
        self.slots[index] = Some(Slot { key, entry });
    }

    /// The slot for `key`.
    #[inline]
    fn index(&self, key: u64) -> usize {
        // Multiplying by a large odd number, here 2^64 divided by the golden ratio,
        // makes every bit of the key affect the highest bits of the product.
        let mixed = key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        (mixed >> (64 - self.slots.len().ilog2())) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c4_test_positions::position;

    fn entry(depth: u8, value: Value, bound: Bound) -> Entry {
        let best = Column::from_index(3).unwrap();
        Entry {
            value,
            bound,
            depth,
            best,
        }
    }

    #[test]
    fn a_slot_takes_16_bytes() {
        assert_eq!(size_of::<Option<Slot>>(), 16);
    }

    #[test]
    fn positions_that_share_a_slot_are_not_confused() {
        // With two slots, five positions have to share.
        let mut table = TranspositionTable::new(1);
        let positions = ["", "1", "12", "123", "1234"].map(position);
        for (depth, position) in (1..).zip(&positions) {
            table.insert(position, entry(depth, Value::DRAW, Bound::Equal));
            assert_eq!(table.get(position).unwrap().depth, depth);
        }
        let kept = positions.iter().filter(|p| table.get(p).is_some()).count();
        assert!((1..=2).contains(&kept), "{kept}");
    }

    #[test]
    fn a_bound_answers_only_outside_the_window_it_rules_out() {
        let [low, middle, high] = [-10, 0, 10].map(Value::bounded_estimate);
        let answers = |bound, alpha, beta| entry(4, middle, bound).answers(4, alpha, beta);
        assert!(answers(Bound::Equal, low, high));
        assert!(answers(Bound::AtLeast, low, middle));
        assert!(!answers(Bound::AtLeast, low, high));
        assert!(answers(Bound::AtMost, middle, high));
        assert!(!answers(Bound::AtMost, low, high));
    }

    #[test]
    fn a_shallow_entry_answers_a_deeper_search_only_if_it_is_proven() {
        let [low, high] = [-10, 10].map(Value::bounded_estimate);
        assert!(!entry(3, Value::bounded_estimate(0), Bound::Equal).answers(4, low, high));
        assert!(entry(3, Value::win(20), Bound::Equal).answers(4, low, high));
    }
}
