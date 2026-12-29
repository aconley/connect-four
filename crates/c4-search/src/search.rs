//! Alpha-beta search.
//!
//! # Minimax
//!
//! To find what a position is worth, try every move, find what each resulting
//! position is worth to the opponent, and take the best for the side to move. That
//! looks ahead one ply (one side's turn) at a time, until the result is certain or
//! the depth runs out. In the second case, a [`Heuristic`] estimates the value.
//!
//! What is good for one side is equally bad for the other, so the value of a move
//! is the opponent's value of the position after it, negated. With that, one
//! function serves both sides: this form is called *negamax*.
//!
//! # Alpha-beta
//!
//! Most of these positions cannot affect the result, and need not be searched.
//! Say that I have found a move that leads to a draw. I try a second move, and see
//! that the opponent has a reply that wins. I will not play the second move, so
//! what the other replies to it lead to does not matter.
//!
//! The search keeps track of this with two numbers, both seen from the side to
//! move:
//!
//! - `alpha` is what the side to move can already get by playing differently here
//!   or earlier. Anything up to `alpha` is of no use to it.
//! - `beta` is the most that the opponent will let it have, because the opponent
//!   can hold it to `beta` by playing differently earlier. Once a move is worth
//!   `beta` or more, the opponent has no reason to allow this position, so the
//!   search skips the other moves. This is a *cutoff*.
//!
//! One ply deeper the sides swap roles, so the two numbers swap places and signs:
//! `(alpha, beta)` becomes `(-beta, -alpha)`.
//!
//! The price is that a value outside this window may be only a bound on the true
//! one. That does no harm, since such a value never decides the move.
//!
//! # Threats
//!
//! A *threat* is an empty cell that would complete four in a line. The board gives
//! all the threats of a side at once, and [`Position::check_threats`] settles many
//! positions with them, without trying any move.
//!
//! So the search never tries a move that lets the opponent win at once, and it sees
//! a loss two plies before it happens.
//!
//! # Looking deeper step by step
//!
//! The caller searches one ply ahead, then two, and so on, until its time is up.
//! That costs little, since each step takes several times as long as the one
//! before, and it always leaves a move from the last finished step. It even saves
//! time: the [transposition table](crate::transposition_table) keeps the best move found
//! for each position, and trying that one first in the next step leads to earlier
//! cutoffs.
//!
//! The table also saves work within a step, because many orders of moves lead to
//! the same position. Mirror images share one entry.

use arrayvec::ArrayVec;
use c4_core::{Bitboard, Cell, Column, Outcome, Position, ThreatCheck};
use c4_players::Deadline;

use crate::heuristic::Heuristic;
use crate::transposition_table::{Bound, Entry, TranspositionTable};
use crate::value::Value;

/// The best move that a [`Searcher`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BestMove {
    pub(crate) column: Column,
    /// What the position is worth to the side to move if it plays there.
    pub(crate) value: Value,
}

/// The error from a search that ran out of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OutOfTime;

/// Searches for the best move, and remembers what it learns about positions, so
/// that a later search of the same game is faster.
pub(crate) struct Searcher<H> {
    heuristic: H,
    table: TranspositionTable,
    /// How many positions all searches so far have tried moves in.
    nodes: u64,
    /// When the search in progress has to stop.
    deadline: Deadline,
}

/// How often to look at the clock, in nodes. This many take well under a
/// millisecond.
const NODES_PER_CLOCK_CHECK: u64 = 1024;

impl<H: Heuristic> Searcher<H> {
    /// Creates a searcher that estimates undecided positions with `heuristic` and
    /// remembers up to 2 to the power of `log2_table_len` positions.
    pub(crate) fn new(heuristic: H, log2_table_len: u32) -> Self {
        Self {
            heuristic,
            table: TranspositionTable::new(log2_table_len),
            nodes: 0,
            deadline: Deadline::Never,
        }
    }

    /// Forgets all positions.
    pub(crate) fn forget(&mut self) {
        self.table.clear();
    }

    /// Finds the best move in `position` by looking `depth` plies ahead, which is at
    /// least 1, or fails once `deadline` has passed.
    ///
    /// Tries the moves in the order of `columns`, which must be the legal ones, and
    /// picks the first of those that are equally good. The sooner the best one comes,
    /// the faster the search.
    ///
    /// # Panics
    ///
    /// Panics if `columns` is empty.
    pub(crate) fn search(
        &mut self,
        position: &Position,
        columns: &[Column],
        depth: u8,
        deadline: Deadline,
    ) -> Result<BestMove, OutOfTime> {
        self.deadline = deadline;
        let mut best: Option<BestMove> = None;
        for &column in columns {
            let after = position.after(column);
            let value = match after.outcome() {
                Some(Outcome::Win(_)) => Value::win(after.piece_count()),
                Some(Outcome::Draw) => Value::DRAW,
                None => {
                    // The value is only needed if it beats the best one so far.
                    let alpha = best.map_or(Value::LOWEST, |best| best.value);
                    -self.negamax(&after.canonical(), depth - 1, Value::LOWEST, -alpha)?
                }
            };
            if best.is_none_or(|best| value > best.value) {
                best = Some(BestMove { column, value });
            }
        }
        Ok(best.expect("there is a legal move"))
    }

    /// The value of `position` for the side to move, `depth` plies ahead. The
    /// position must be in canonical form, and the game not over. The
    /// [module documentation](self) explains the method.
    ///
    /// The value is only needed if it lies strictly between `alpha` and `beta`.
    /// Otherwise the result may be a bound on it: at most `alpha`, or at least
    /// `beta`.
    fn negamax(
        &mut self,
        position: &Position,
        depth: u8,
        alpha: Value,
        beta: Value,
    ) -> Result<Value, OutOfTime> {
        let pieces = position.piece_count();
        if pieces == Cell::COUNT {
            return Ok(Value::DRAW);
        }
        let moves = match position.check_threats() {
            ThreatCheck::WinsNow => return Ok(Value::win(pieces + 1)),
            ThreatCheck::LosesNext => return Ok(-Value::win(pieces + 2)),
            ThreatCheck::SafeMoves(moves) => moves,
        };
        if depth == 0 {
            return Ok(self.heuristic.estimate(position));
        }
        // Use what an earlier search found, if that is enough.
        let known = self.table.get(position);
        if let Some(entry) = known
            && entry.answers(depth, alpha, beta)
        {
            return Ok(entry.value);
        }
        self.nodes += 1;
        if self.nodes.is_multiple_of(NODES_PER_CLOCK_CHECK) && self.deadline.has_passed() {
            return Err(OutOfTime);
        }

        let children = promising_first(position, moves, known.map(|entry| entry.best));
        let mut best = children[0].column;
        let mut value = Value::LOWEST;
        for child in &children {
            // A move has to beat the best one so far to be of use. The child is seen
            // from the opponent's side, which turns the window around.
            let child_alpha = value.max(alpha);
            let canonical = child.position.canonical();
            let child_value = -self.negamax(&canonical, depth - 1, -beta, -child_alpha)?;
            if child_value > value {
                value = child_value;
                best = child.column;
            }
            if value >= beta {
                break;
            }
        }
        let bound = if value >= beta {
            Bound::AtLeast
        } else if value > alpha {
            Bound::Equal
        } else {
            Bound::AtMost
        };
        let entry = Entry {
            value,
            bound,
            depth,
            best,
        };
        self.table.insert(position, entry);
        Ok(value)
    }
}

/// A position that can follow another.
struct Child {
    /// The move that leads to it.
    column: Column,
    position: Position,
    /// How promising the move looks. Lower is better.
    rank: (bool, i8, u8),
}

/// The positions after the `moves` in `position`, in the order in which to search
/// them: the sooner a good move comes, the more of the others can be skipped.
fn promising_first(
    position: &Position,
    moves: Bitboard,
    best_before: Option<Column>,
) -> ArrayVec<Child, { Column::COUNT }> {
    let mover = position.to_move();
    let mut children: ArrayVec<Child, { Column::COUNT }> = moves
        .columns()
        .map(|column| {
            let after = position.after(column);
            // What was best in an earlier search probably still is. After that, the
            // moves that make the most threats come first, and then the ones near
            // the center, which are part of the most lines.
            let was_best = Some(column) == best_before;
            let threats = after.threats(mover).count() as i8;
            let from_center = column.index().abs_diff(Column::COUNT / 2) as u8;
            Child {
                column,
                position: after,
                rank: (!was_best, -threats, from_center),
            }
        })
        .collect();
    children.sort_unstable_by_key(|child| child.rank);
    children
}

#[cfg(test)]
mod tests {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::time::{Duration, Instant};

    use proptest::prelude::*;

    use super::*;
    use crate::heuristic::ThreatsAndLines;
    use c4_test_positions::{any_position, position, position_with};

    /// Large enough for these tests.
    const LOG2_TABLE_LEN: u32 = 14;

    /// Gives each position a made-up value that depends on the seed. A search that
    /// is right with this does not rely on the heuristic making sense.
    struct MadeUp {
        seed: u64,
    }

    impl Heuristic for MadeUp {
        fn estimate(&self, position: &Position) -> Value {
            let mut hasher = DefaultHasher::new();
            // Mirror images must get the same value.
            (self.seed, position.canonical().key()).hash(&mut hasher);
            // Few different values, so that moves are often equally good.
            Value::bounded_estimate((hasher.finish() % 21) as i16 - 10)
        }
    }

    fn legal_columns(position: &Position) -> Vec<Column> {
        position.legal_moves().collect()
    }

    /// Searches with nothing remembered.
    fn search(position: &Position, depth: u8, heuristic: impl Heuristic) -> BestMove {
        let mut searcher = Searcher::new(heuristic, LOG2_TABLE_LEN);
        let columns = legal_columns(position);
        searcher
            .search(position, &columns, depth, Deadline::Never)
            .unwrap()
    }

    /// The value of `position` by the definition of minimax: without a window or a
    /// table. Uses the threats only where the depth runs out.
    fn minimax(position: &Position, depth: u8, heuristic: &impl Heuristic) -> Value {
        match position.outcome() {
            // The side that has just moved has won.
            Some(Outcome::Win(_)) => return -Value::win(position.piece_count()),
            Some(Outcome::Draw) => return Value::DRAW,
            None => {}
        }
        if depth == 0 {
            let pieces = position.piece_count();
            return match position.check_threats() {
                ThreatCheck::WinsNow => Value::win(pieces + 1),
                ThreatCheck::LosesNext => -Value::win(pieces + 2),
                ThreatCheck::SafeMoves(_) => heuristic.estimate(position),
            };
        }
        let values = position
            .legal_moves()
            .map(|column| -minimax(&position.after(column), depth - 1, heuristic));
        values.max().expect("a game that is not over has a move")
    }

    proptest! {
        #[test]
        fn search_finds_the_minimax_value_with_any_heuristic(
            position in any_position(),
            seed in any::<u64>(),
            depth in 1..5u8,
        ) {
            let expected = minimax(&position, depth, &MadeUp { seed });
            let found = search(&position, depth, MadeUp { seed });
            prop_assert_eq!(found.value, expected);
            // The move is worth what the search says.
            let after = position.after(found.column);
            prop_assert_eq!(-minimax(&after, depth - 1, &MadeUp { seed }), expected);
        }

        #[test]
        fn growing_depth_ends_with_the_exact_value(
            position in position_with(30..Cell::COUNT),
            seed in any::<u64>(),
        ) {
            let mut searcher = Searcher::new(MadeUp { seed }, LOG2_TABLE_LEN);
            let expected = minimax(&position, Cell::COUNT as u8, &MadeUp { seed });
            let columns = legal_columns(&position);
            for depth in 1..=(Cell::COUNT - position.piece_count()) as u8 {
                let best = searcher.search(&position, &columns, depth, Deadline::Never).unwrap();
                // A win or loss that is found early is already right.
                if best.value.is_decided() {
                    prop_assert_eq!(best.value, expected);
                }
            }
            let depth = (Cell::COUNT - position.piece_count()) as u8;
            let last = searcher.search(&position, &columns, depth, Deadline::Never).unwrap();
            prop_assert_eq!(last.value, expected);
        }
    }

    #[test]
    fn the_first_of_equally_good_moves_is_chosen() {
        // The board is symmetric, so columns 3 and 5 are equally good.
        let position = position("44");
        let best = |columns: &str| {
            let columns: Vec<Column> = columns
                .chars()
                .map(|name| name.to_string().parse().unwrap())
                .collect();
            let mut searcher = Searcher::new(ThreatsAndLines, LOG2_TABLE_LEN);
            let best = searcher
                .search(&position, &columns, 5, Deadline::Never)
                .unwrap();
            best.column.to_string()
        };
        assert_eq!(best("35"), "3");
        assert_eq!(best("53"), "5");
    }

    #[test]
    fn a_win_is_found_before_it_happens() {
        // X has two in the middle of the bottom row, open at both ends, and is to
        // move. A third one next to them wins with the fourth.
        let best = search(&position("4433"), 1, ThreatsAndLines);
        assert_eq!(best.value, Value::win(7));
    }

    #[test]
    fn a_search_fails_when_its_time_is_up_and_can_be_repeated() {
        let position = Position::new();
        let columns = legal_columns(&position);
        let mut searcher = Searcher::new(ThreatsAndLines, LOG2_TABLE_LEN);
        let start = Instant::now();
        let result = searcher.search(&position, &columns, Cell::COUNT as u8, Deadline::At(start));
        assert_eq!(result, Err(OutOfTime));
        assert!(start.elapsed() < Duration::from_secs(1));
        // What it did in the meantime does not make a later search wrong.
        let best = searcher
            .search(&position, &columns, 5, Deadline::Never)
            .unwrap();
        assert_eq!(best.value, minimax(&position, 5, &ThreatsAndLines));
    }

    #[test]
    fn trying_good_moves_first_keeps_the_search_small() {
        // The search needs about 68,000 nodes. Without trying the best move of the depth
        // before first, it needs about
        // 155,000.
        let mut searcher = Searcher::new(ThreatsAndLines, 18);
        let position = position("4415562");
        let columns = legal_columns(&position);
        for depth in 1..=15 {
            searcher
                .search(&position, &columns, depth, Deadline::Never)
                .unwrap();
        }
        let nodes = searcher.nodes;
        assert!(nodes < 90_000, "{nodes} nodes");
    }
}
