//! The search for the exact score of a position.
//!
//! This is an alpha-beta search, like the one that `c4-search` explains in the
//! documentation of its module `search`, but it goes to the end of the game. That makes a
//! few things different.
//!
//! # First who wins, then how soon
//!
//! A search is fastest if it only has to answer one question with yes or no, because then
//! it can skip the most moves. So the solver asks a series of them:
//!
//! 1. Is it a win, a draw or a loss?
//! 2. If it is a win, is there a sooner one than the one found? Repeat until there is not.
//!    For a loss, ask in the same way whether it can come sooner.
//!
//! For example, the first search may find a win with the 31st piece. A second one, which
//! only looks for sooner wins, finds one with the 25th, and a third one finds nothing
//! sooner. So the score is a win with the 25th piece. What a search learns stays in the
//! [table](crate::transposition_table), so the later ones do not start from nothing.
//!
//! # Limits known in advance
//!
//! Without trying a move, [`Position::check_threats`] finds the wins with the next piece
//! and the losses with the one after. If there are neither, the best that the side to
//! move can hope for is a win with its second piece from now, and the worst is a loss
//! with the opponent's second. If the search asks for more than that, it is answered.
//!
//! # Openings
//!
//! The first moves of the game take the longest to solve. Their scores were worked out
//! once and are part of the program: see the module [`openings`](crate::openings).
//!
//! # Looking up all the moves first
//!
//! One move that is good enough settles a position. So before searching any move, the
//! solver looks whether the table already has such a one.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::thread;

use arrayvec::ArrayVec;
use c4_core::{Bitboard, Cell, Column, Position, ThreatCheck};

use crate::Score;
use crate::openings::{self, Openings};
use crate::transposition_table::{Bound, Entry, TranspositionTable};

/// Finds the exact scores of positions.
///
/// It remembers what it learns in a table of 64 MiB, so positions of the same game are
/// solved faster one after the other. Several threads can use one solver at the same time,
/// and then help each other through the table.
///
/// The time depends on the number of pieces on the board. With 12 pieces or more, a
/// position takes a few hundredths of a second, and with 7 or 8 usually a second or two.
/// With fewer, the score is known in advance.
pub struct Solver {
    table: TranspositionTable,
    /// Scores known in advance, by the key of the canonical position.
    openings: Openings,
}

/// 64 MiB.
const LOG2_TABLE_LEN: u32 = 23;

/// What a move is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveScore {
    /// The move.
    pub column: Column,
    /// The score of the position after it, for the side that moves.
    pub score: Score,
}

impl Solver {
    /// Creates a solver that knows the scores of `openings`, by the key of the canonical
    /// position, and nothing else yet.
    pub(crate) fn new(openings: Openings) -> Self {
        Self {
            table: TranspositionTable::new(LOG2_TABLE_LEN),
            openings,
        }
    }

    /// The solver that everything in a program shares, so that they learn from each
    /// other and one table is enough. It is created when it is first asked for.
    pub fn shared() -> &'static Self {
        static SHARED: LazyLock<Solver> = LazyLock::new(|| Solver::new(openings::built_in()));
        &SHARED
    }

    /// Finds what each legal move in `position` is worth, on as many threads as the
    /// computer can run at once, and calls `report` with each result when it is ready.
    ///
    /// Soon after `cancel` becomes true it stops, without the results that are missing.
    pub fn score_moves(
        &self,
        position: &Position,
        cancel: &AtomicBool,
        report: impl Fn(MoveScore) + Sync,
    ) {
        let columns: ArrayVec<Column, { Column::COUNT }> = position.legal_moves().collect();
        for_each_on_all_cores(&columns, |&column| {
            let Ok(score) = self.solve_unless(cancel, &position.after(column)) else {
                return;
            };
            // The score after the move is the opponent's.
            let score = -score;
            report(MoveScore { column, score });
        });
    }

    /// What each move in `position` is worth, column by column from the left, with
    /// `None` where no move is legal. It takes as long as
    /// [`score_moves`](Self::score_moves) takes to report everything.
    pub fn scores_by_column(&self, position: &Position) -> [Option<Score>; Column::COUNT] {
        self.scores_unless(&AtomicBool::new(false), position)
            .expect("nobody cancels this")
    }

    /// [`scores_by_column`](Self::scores_by_column), unless `cancel` becomes true.
    pub(crate) fn scores_unless(
        &self,
        cancel: &AtomicBool,
        position: &Position,
    ) -> Result<[Option<Score>; Column::COUNT], Cancelled> {
        let scores = Mutex::new([None; Column::COUNT]);
        self.score_moves(position, cancel, |MoveScore { column, score }| {
            scores.lock().expect("no thread panics")[column.index()] = Some(score);
        });
        if cancel.load(Ordering::Relaxed) {
            return Err(Cancelled);
        }
        Ok(scores.into_inner().expect("no thread panics"))
    }

    /// The score of `position` for the side to move, unless `cancel` becomes true.
    pub(crate) fn solve_unless(
        &self,
        cancel: &AtomicBool,
        position: &Position,
    ) -> Result<Score, Cancelled> {
        if let Some(score) = Score::of_finished(position) {
            return Ok(score);
        }
        let position = position.canonical();
        if let Some(&score) = self.openings.get(&position.key()) {
            return Ok(score);
        }
        let mut search = Search {
            table: &self.table,
            cancel,
            nodes: 0,
        };
        // Who wins? A score above a draw means "a win at least as soon as this one", and one
        // below it "a loss at least as soon".
        let mut score = search.negamax(
            &position,
            Score::DRAW.next_lower(),
            Score::DRAW.next_higher(),
        )?;
        // How soon? Each search looks only for something more extreme than `score`.
        while score.is_win() {
            let sooner = search.negamax(&position, score, score.next_higher())?;
            if sooner <= score {
                break;
            }
            score = sooner;
        }
        while score.is_loss() {
            let sooner = search.negamax(&position, score.next_lower(), score)?;
            if sooner >= score {
                break;
            }
            score = sooner;
        }
        Ok(score)
    }
}

/// The error from a search that was cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cancelled;

/// Calls `work` with each of `items`, on as many threads as the computer can run at
/// once. Each thread takes the next item when it is done with one.
pub(crate) fn for_each_on_all_cores<T: Sync>(items: &[T], work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    let take_items = || {
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
            work(item);
        }
    };
    let threads = thread::available_parallelism().map_or(1, usize::from);
    thread::scope(|scope| {
        for _ in 0..threads.min(items.len()) {
            scope.spawn(take_items);
        }
    });
}

/// A search in progress, on one thread.
struct Search<'a> {
    table: &'a TranspositionTable,
    /// Whether to stop.
    cancel: &'a AtomicBool,
    /// How many positions it has tried moves in.
    nodes: u64,
}

impl Search<'_> {
    /// The score of `position` for the side to move, if it lies strictly between `alpha`
    /// and `beta`. Otherwise a bound on it: a result of `alpha` or less means that the
    /// score is no higher than the result, and one of `beta` or more that it is no lower.
    ///
    /// The position must be in canonical form, and nobody may have won.
    fn negamax(
        &mut self,
        position: &Position,
        mut alpha: Score,
        mut beta: Score,
    ) -> Result<Score, Cancelled> {
        let pieces = position.piece_count();
        if pieces == Cell::COUNT {
            return Ok(Score::DRAW);
        }
        let moves = match position.check_threats() {
            ThreatCheck::WinsNow => return Ok(Score::win(pieces + 1)),
            ThreatCheck::LosesNext => return Ok(-Score::win(pieces + 2)),
            ThreatCheck::SafeMoves(moves) => moves,
        };
        // The best and the worst that are left. See the module documentation.
        let highest = Score::win_or_draw(pieces + 3);
        if highest <= alpha {
            return Ok(highest);
        }
        beta = beta.min(highest);
        let lowest = -Score::win_or_draw(pieces + 4);
        if lowest >= beta {
            return Ok(lowest);
        }
        alpha = alpha.max(lowest);

        // Use what an earlier search found, if that is enough.
        if let Some(entry) = self.table.get(position) {
            match entry.bound {
                Bound::AtLeast if entry.score >= beta => return Ok(entry.score),
                Bound::AtMost if entry.score <= alpha => return Ok(entry.score),
                Bound::AtLeast => alpha = alpha.max(entry.score),
                Bound::AtMost => beta = beta.min(entry.score),
            }
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Cancelled);
        }
        let nodes_before = self.nodes;
        self.nodes += 1;

        let children = promising_first(position, moves);
        // If the opponent gets at most `-beta` after a move, that move is worth at least
        // `beta`.
        for child in &children {
            if let Some(entry) = self.table.get(child)
                && entry.bound == Bound::AtMost
                && -entry.score >= beta
            {
                return Ok(-entry.score);
            }
        }

        let mut best = lowest;
        let mut bound = Bound::AtMost;
        for child in &children {
            // The child is seen from the opponent's side, which turns the window around.
            let score = -self.negamax(child, -beta, -alpha)?;
            best = best.max(score);
            if best >= beta {
                bound = Bound::AtLeast;
                break;
            }
            alpha = alpha.max(best);
        }
        let entry = Entry { score: best, bound };
        self.table
            .insert(position, entry, self.nodes - nodes_before);
        Ok(best)
    }
}

/// The positions after the `moves` in `position`, in canonical form and in the order in
/// which to search them: the sooner a good move comes, the more of the others can be
/// skipped.
#[inline]
fn promising_first(position: &Position, moves: Bitboard) -> ArrayVec<Position, { Column::COUNT }> {
    let mover = position.to_move();
    let mut children: ArrayVec<_, { Column::COUNT }> = moves
        .columns()
        .map(|column| {
            // The moves that make the most threats come first, and then the ones near the
            // center, which are part of the most lines.
            let after = position.after(column);
            let threats = after.threats(mover).count() as i8;
            let from_center = column.index().abs_diff(Column::COUNT / 2) as u8;
            ((-threats, from_center), after)
        })
        .collect();
    children.sort_unstable_by_key(|&(rank, _)| rank);
    children
        .into_iter()
        .map(|(_, after)| after.canonical())
        .collect()
}

#[cfg(test)]
mod tests {
    use c4_core::Outcome;
    use c4_test_positions::{position, position_with};
    use proptest::prelude::*;

    use super::*;

    /// A solver with a small table, which is quick to create.
    fn small_solver() -> Solver {
        Solver {
            table: TranspositionTable::new(16),
            openings: Openings::new(),
        }
    }

    fn solve(solver: &Solver, position: &Position) -> Score {
        let never = AtomicBool::new(false);
        solver.solve_unless(&never, position).unwrap()
    }

    /// The score found by trying every move to the end of the game.
    fn by_trying_everything(position: &Position) -> Score {
        match position.outcome() {
            Some(Outcome::Win(_)) => -Score::win(position.piece_count()),
            Some(Outcome::Draw) => Score::DRAW,
            None => position
                .legal_moves()
                .map(|column| -by_trying_everything(&position.after(column)))
                .max()
                .expect("the game is not over"),
        }
    }

    /// What `score_moves` reports, by column.
    fn all_scores(solver: &Solver, position: &Position) -> Vec<MoveScore> {
        let scores = Mutex::new(Vec::new());
        solver.score_moves(position, &AtomicBool::new(false), |score| {
            scores.lock().unwrap().push(score);
        });
        let mut scores = scores.into_inner().unwrap();
        scores.sort_by_key(|score| score.column);
        scores
    }

    #[test]
    fn wins_in_sight_are_counted_to_the_last_piece() {
        for (moves, score) in [
            // Three in a column, and the 7th piece makes four.
            ("121212", Score::win(7)),
            // X has two ways to complete the row, whatever O does.
            ("33445", -Score::win(7)),
            // X can get there with its next piece.
            ("3344", Score::win(7)),
            // The game is over: the side to move has lost.
            ("1212121", -Score::win(7)),
        ] {
            assert_eq!(solve(&small_solver(), &position(moves)), score, "{moves}");
        }
    }

    #[test]
    fn the_first_moves_have_the_published_scores() {
        // The first side wins with the 41st piece from the middle. Next to it the game is
        // drawn, and further out the second side wins, with the 42nd piece or the 40th.
        let scores = Solver::shared().scores_by_column(&Position::new());
        let far = Some(-Score::win(40));
        let near = Some(-Score::win(42));
        let draw = Some(Score::DRAW);
        let middle = Some(Score::win(41));
        assert_eq!(scores, [far, near, draw, middle, draw, near, far]);
    }

    #[test]
    fn a_position_in_the_openings_is_not_searched() {
        // Far from the truth, which is a win for the side to move.
        let wrong = -Score::win(40);
        let start = position("3344");
        let solver = Solver {
            openings: Openings::from([(start.canonical().key(), wrong)]),
            ..small_solver()
        };
        assert_eq!(solve(&solver, &start), wrong);
        assert_eq!(solve(&solver, &start.mirrored()), wrong);
    }

    #[test]
    fn a_full_board_is_a_draw() {
        let drawn = position("547125662261271266215743771576315353334444");
        assert_eq!(solve(&small_solver(), &drawn), Score::DRAW);
    }

    #[test]
    fn score_moves_scores_each_move_for_the_side_that_makes_it() {
        // The columns 1 and 2 hold three pieces of X and three of O. So X wins at once in
        // column 1, and unless it plays there or in column 2, O wins with the next move.
        let position = position("6477353636445377121212");
        let scores = all_scores(&small_solver(), &position);
        assert_eq!(scores.len(), 7);
        for MoveScore { column, score } in scores {
            let expected = match column.index() {
                0 => Score::win(23),
                // Blocks O, so the game goes on.
                1 => continue,
                _ => -Score::win(24),
            };
            assert_eq!(score, expected, "{column}");
        }
    }

    #[test]
    fn full_columns_are_not_scored() {
        // Column 4 is full.
        let position = position("44444423356622");
        let scores = all_scores(&small_solver(), &position);
        let columns: Vec<_> = scores.iter().map(|score| score.column).collect();
        assert_eq!(columns, position.legal_moves().collect::<Vec<_>>());
        assert_eq!(columns.len(), 6);
    }

    #[test]
    fn a_cancelled_search_reports_nothing() {
        // Without the cancelling, this would take minutes.
        small_solver().score_moves(&Position::new(), &AtomicBool::new(true), |score| {
            panic!("{score:?}");
        });
    }

    #[test]
    fn threads_that_share_a_table_get_the_right_scores() {
        let positions = ["5313125146247641", "7756551736223453", "7465171563612316"].map(position);
        let alone = positions.map(|position| all_scores(&small_solver(), &position));
        let shared = small_solver();
        thread::scope(|scope| {
            for (position, expected) in positions.iter().zip(&alone) {
                let shared = &shared;
                scope.spawn(move || assert_eq!(&all_scores(shared, position), expected));
            }
        });
    }

    proptest! {
        #[test]
        fn solving_agrees_with_trying_everything(position in position_with(31..42)) {
            prop_assert_eq!(solve(&small_solver(), &position), by_trying_everything(&position));
        }

        #[test]
        fn a_score_follows_from_those_of_the_moves(position in position_with(18..42)) {
            // One solver for both, so that the table must stay right between searches.
            let solver = small_solver();
            let best = all_scores(&solver, &position).iter().map(|m| m.score).max();
            prop_assert_eq!(Some(solve(&solver, &position)), best);
            prop_assert_eq!(solve(&solver, &position.mirrored()), solve(&solver, &position));
        }
    }
}
