//! Counts how many of a player's moves were good.

use std::ops::AddAssign;

use c4_core::Column;

use crate::{GradedPosition, Score};

/// How good a player's moves in [graded positions](GradedPosition) were, by the stage
/// of the game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveGrades {
    stages: [MoveCounts; Self::STAGES.len()],
}

impl MoveGrades {
    /// The stages of the game, by the number of pieces on the board. They cover the
    /// numbers that the [graded positions](crate::graded_positions) have.
    pub const STAGES: [&str; 3] = ["4 to 15", "16 to 27", "28 to 39"];

    /// Counts the move into `column` in the position `graded`.
    pub fn add(&mut self, graded: &GradedPosition, column: Column) -> Result<(), FullColumn> {
        let score = graded.scores[column.index()].ok_or(FullColumn(column))?;
        let best = graded
            .scores
            .iter()
            .flatten()
            .copied()
            .fold(score, Score::max);
        // A win, a draw or a loss, ordered as scores are.
        let result = |score: Score| score.cmp(&Score::DRAW);
        let stage = match graded.game.moves().len() {
            ..16 => 0,
            16..28 => 1,
            _ => 2,
        };
        self.stages[stage] += MoveCounts {
            moves: 1,
            without_mistake: u32::from(result(score) == result(best)),
            exact: u32::from(score == best),
        };
        Ok(())
    }

    /// The counts for each of the [`STAGES`](Self::STAGES).
    pub fn by_stage(&self) -> [MoveCounts; Self::STAGES.len()] {
        self.stages
    }

    /// The counts for the whole game.
    pub fn total(&self) -> MoveCounts {
        let mut total = MoveCounts::default();
        for counts in self.stages {
            total += counts;
        }
        total
    }
}

/// How many moves of one kind of position were good.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveCounts {
    /// All moves.
    pub moves: u32,
    /// Those that don't give away a win or a draw.
    pub without_mistake: u32,
    /// Those that no other move beats: they also win as soon, or lose as late, as
    /// possible.
    pub exact: u32,
}

impl MoveCounts {
    /// The share of moves without a mistake, from 0 to 1. Not a number if there are no
    /// moves.
    pub fn share_without_mistake(&self) -> f64 {
        f64::from(self.without_mistake) / f64::from(self.moves)
    }

    /// The share of exact moves, from 0 to 1. Not a number if there are no moves.
    pub fn share_exact(&self) -> f64 {
        f64::from(self.exact) / f64::from(self.moves)
    }
}

impl AddAssign for MoveCounts {
    fn add_assign(&mut self, other: Self) {
        self.moves += other.moves;
        self.without_mistake += other.without_mistake;
        self.exact += other.exact;
    }
}

/// The error from grading a move that is not legal, because its column is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("column {0} is full")]
pub struct FullColumn(pub Column);

#[cfg(test)]
mod tests {
    use c4_players::{Game, random_game};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;

    /// Some game of `pieces` moves that is not over.
    fn random_unfinished_game(pieces: usize) -> Game {
        let mut rng = StdRng::seed_from_u64(0);
        std::iter::repeat_with(|| random_game(pieces, &mut rng))
            .flatten()
            .find(|game| !game.is_over())
            .unwrap()
    }

    /// A position with `pieces` pieces whose moves have these scores: `None` for a full
    /// column. Which moves led to it makes no difference to the grades.
    fn graded(pieces: usize, scores: [Option<i8>; 7]) -> GradedPosition {
        GradedPosition {
            game: random_unfinished_game(pieces),
            scores: scores.map(|score| score.map(|number| Score::try_from(number).unwrap())),
        }
    }

    /// The counts after the move into the column called `name`.
    fn judged(scores: [Option<i8>; 7], name: &str) -> Result<MoveCounts, FullColumn> {
        let mut grades = MoveGrades::default();
        grades.add(&graded(30, scores), name.parse().unwrap())?;
        Ok(grades.total())
    }

    #[test]
    fn a_move_is_a_mistake_only_if_it_gives_away_a_win_or_a_draw() {
        // A quick win, a slower one, a draw, two losses, and two full columns.
        let all = [Some(5), Some(2), Some(0), Some(-2), Some(-5), None, None];
        // Without a win: a draw and a loss.
        let drawn = [Some(0), Some(-3), None, None, None, None, None];
        // Without a draw: a later and a sooner loss.
        let lost = [Some(-1), Some(-7), None, None, None, None, None];
        for (scores, column, without_mistake, exact) in [
            (all, "1", 1, 1),
            // The win is kept, but it is slower.
            (all, "2", 1, 0),
            (all, "3", 0, 0),
            (all, "4", 0, 0),
            (drawn, "1", 1, 1),
            (drawn, "2", 0, 0),
            (lost, "1", 1, 1),
            (lost, "2", 1, 0),
        ] {
            let counts = MoveCounts {
                moves: 1,
                without_mistake,
                exact,
            };
            assert_eq!(judged(scores, column), Ok(counts), "{scores:?} {column}");
        }
    }

    #[test]
    fn a_full_column_is_an_error() {
        let error = judged([None; 7], "3").unwrap_err();
        assert_eq!(error.to_string(), "column 3 is full");
    }

    #[test]
    fn moves_are_counted_by_the_pieces_on_the_board() {
        let mut grades = MoveGrades::default();
        for pieces in [4, 15, 16, 27, 28, 39, 39] {
            let position = graded(pieces, [Some(1); 7]);
            grades.add(&position, "1".parse().unwrap()).unwrap();
        }
        assert_eq!(grades.by_stage().map(|counts| counts.moves), [2, 2, 3]);
        assert_eq!(grades.total().moves, 7);
    }

    #[test]
    fn shares_are_of_all_moves() {
        let counts = MoveCounts {
            moves: 8,
            without_mistake: 6,
            exact: 2,
        };
        assert_eq!(counts.share_without_mistake(), 0.75);
        assert_eq!(counts.share_exact(), 0.25);
    }
}
