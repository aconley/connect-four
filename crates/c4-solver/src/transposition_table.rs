//! What the solver remembers about positions, shared by all threads.
//!
//! Many orders of moves lead to the same position, which is called a transposition. With
//! this table, it is searched only once.

use std::sync::atomic::{AtomicU64, Ordering};

use c4_core::Position;

use crate::Score;

/// What an [`Entry`]'s score says about the exact one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bound {
    /// The exact score is this or higher.
    AtLeast,
    /// The exact score is this or lower.
    AtMost,
}

/// What a search found out about a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The score for the side to move, as `bound` says.
    pub(crate) score: Score,
    pub(crate) bound: Bound,
}

/// Remembers one [`Entry`] for each of many positions, in a fixed amount of memory.
///
/// # Slots
///
/// The slots come in pairs, and a position can be in either slot of one pair. When
/// others already fill both, the first slot keeps the entry that took the most work, and
/// the second takes whatever comes. So the costly results of early positions survive the
/// flood of cheap ones, which are only useful for a moment.
///
/// # Threads
///
/// An entry and the key of its position fit in one 64-bit number, which a thread reads or
/// writes in one step. So no thread can see half of an entry, and no locks are needed.
/// When two threads write at the same time one result can get lost, which only costs time.
///
/// | Bits | Content |
/// | --- | --- |
/// | 0 to 48 | [`Position::key`] |
/// | 49 to 55 | [`Score::to_index`] |
/// | 56 | 1 for [`Bound::AtLeast`] |
/// | 57 to 62 | how much work it took: the number of binary digits of the node count |
///
/// An empty slot is 0. No entry is, since no key is.
pub(crate) struct TranspositionTable {
    /// Its length is a power of two.
    slots: Vec<AtomicU64>,
}

/// How many bits [`Position::key`] takes.
pub(crate) const KEY_BITS: u32 = 49;
pub(crate) const KEY_MASK: u64 = (1 << KEY_BITS) - 1;
const SCORE_MASK: u64 = 0x7F;
const BOUND_SHIFT: u32 = KEY_BITS + 7;
const WORK_SHIFT: u32 = BOUND_SHIFT + 1;

const _: () = assert!(Score::INDEX_COUNT <= SCORE_MASK + 1);

impl TranspositionTable {
    /// An empty table with 2 to the power of `log2_len` slots of 8 bytes, at least two.
    pub(crate) fn new(log2_len: u32) -> Self {
        assert!(log2_len >= 1, "the slots come in pairs");
        Self {
            slots: (0..1_usize << log2_len)
                .map(|_| AtomicU64::new(0))
                .collect(),
        }
    }

    /// What is known about `position`.
    #[inline]
    pub(crate) fn get(&self, position: &Position) -> Option<Entry> {
        let key = position.key();
        let [first, second] = self.pair(key);
        let mut bits = first.load(Ordering::Relaxed);
        if bits & KEY_MASK != key {
            bits = second.load(Ordering::Relaxed);
            if bits & KEY_MASK != key {
                return None;
            }
        }
        Some(Entry {
            score: Score::from_index(bits >> KEY_BITS & SCORE_MASK),
            bound: if bits >> BOUND_SHIFT & 1 == 1 {
                Bound::AtLeast
            } else {
                Bound::AtMost
            },
        })
    }

    /// Remembers `entry` for `position`, which took a search of `nodes` nodes.
    #[inline]
    pub(crate) fn insert(&self, position: &Position, entry: Entry, nodes: u64) {
        let key = position.key();
        let work = u64::from(u64::BITS - nodes.leading_zeros()).min(63);
        let bits = key
            | entry.score.to_index() << KEY_BITS
            | u64::from(entry.bound == Bound::AtLeast) << BOUND_SHIFT
            | work << WORK_SHIFT;
        let [first, second] = self.pair(key);
        let old = first.load(Ordering::Relaxed);
        if old & KEY_MASK == key {
            first.store(bits, Ordering::Relaxed);
        } else if work >= old >> WORK_SHIFT {
            // The entry that has to leave the first slot is still worth more than most.
            second.store(old, Ordering::Relaxed);
            first.store(bits, Ordering::Relaxed);
        } else {
            second.store(bits, Ordering::Relaxed);
        }
    }

    /// The two slots for `key`.
    #[inline]
    fn pair(&self, key: u64) -> [&AtomicU64; 2] {
        // Multiplying by a large odd number, here 2^64 divided by the golden ratio,
        // makes every bit of the key affect the highest bits of the product.
        let mixed = key.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let index = (mixed >> (64 - self.slots.len().ilog2())) as usize;
        [&self.slots[index & !1], &self.slots[index | 1]]
    }
}

#[cfg(test)]
mod tests {
    use c4_test_positions::{any_position, position};
    use proptest::prelude::*;

    use super::*;

    const AT_MOST_DRAW: Entry = Entry {
        score: Score::DRAW,
        bound: Bound::AtMost,
    };

    /// A table with one pair of slots, which every position shares.
    fn one_pair() -> TranspositionTable {
        TranspositionTable::new(1)
    }

    #[test]
    fn an_empty_table_knows_nothing() {
        assert_eq!(one_pair().get(&position("")), None);
        assert_eq!(one_pair().get(&position("4")), None);
    }

    #[test]
    fn the_costly_entry_stays_and_the_cheap_ones_take_turns() {
        let table = one_pair();
        let [costly, cheap, cheaper] = ["1", "2", "3"].map(position);
        table.insert(&costly, AT_MOST_DRAW, 1000);
        table.insert(&cheap, AT_MOST_DRAW, 10);
        table.insert(&cheaper, AT_MOST_DRAW, 1);
        assert_eq!(table.get(&costly), Some(AT_MOST_DRAW));
        assert_eq!(table.get(&cheap), None);
        assert_eq!(table.get(&cheaper), Some(AT_MOST_DRAW));
    }

    #[test]
    fn a_costlier_entry_moves_the_other_to_the_second_slot() {
        let table = one_pair();
        let [first, costlier] = ["1", "2"].map(position);
        table.insert(&first, AT_MOST_DRAW, 10);
        table.insert(&costlier, AT_MOST_DRAW, 1000);
        assert!(table.get(&first).is_some());
        assert!(table.get(&costlier).is_some());
    }

    #[test]
    fn the_latest_entry_for_a_position_replaces_the_one_before() {
        let table = one_pair();
        let position = position("4");
        table.insert(&position, AT_MOST_DRAW, 1000);
        let better = Entry {
            score: -Score::win(20),
            bound: Bound::AtMost,
        };
        table.insert(&position, better, 1);
        assert_eq!(table.get(&position), Some(better));
    }

    proptest! {
        #[test]
        fn an_entry_comes_back_as_it_was(
            position in any_position(),
            index in 0..Score::INDEX_COUNT,
            is_lower_bound: bool,
            nodes in 1..=u64::MAX,
        ) {
            let bound = if is_lower_bound { Bound::AtLeast } else { Bound::AtMost };
            let entry = Entry { score: Score::from_index(index), bound };
            let table = one_pair();
            table.insert(&position, entry, nodes);
            prop_assert_eq!(table.get(&position), Some(entry));
        }
    }
}
