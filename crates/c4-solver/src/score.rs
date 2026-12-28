//! Exact results of positions.

use std::ops::Neg;

use c4_core::{Cell, Outcome, Position};
use c4_players::ForcedResult;
use serde::{Deserialize, Serialize};

/// The result of a position if both sides play perfectly from there, as one side sees
/// it: usually the side to move.
///
/// Higher is better for that side: a win is above a draw, which is above a loss. Among
/// wins, the sooner one is higher, and among losses the later one. The other side's score
/// is the negation.
///
/// A win is counted by the number of pieces that the board holds at the end of the game,
/// not by the moves that are left. So a score stays the same from move to move for as
/// long as both sides play perfectly, except for its sign.
///
/// It is a whole number: 0 for a draw, positive for a win and negative for a loss. Its
/// size is 43 minus the pieces on the board at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i8", into = "i8")]
pub struct Score(i8);

/// The error from reading a number that is no [`Score`]. Holds the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} is not a score: it must be from -{best} to {best}", best = Score::BEST.0)]
pub struct ScoreOutOfRange(i8);

impl TryFrom<i8> for Score {
    type Error = ScoreOutOfRange;

    fn try_from(number: i8) -> Result<Self, ScoreOutOfRange> {
        if (-Self::BEST.0..=Self::BEST.0).contains(&number) {
            Ok(Self(number))
        } else {
            Err(ScoreOutOfRange(number))
        }
    }
}

impl From<Score> for i8 {
    fn from(score: Score) -> Self {
        score.0
    }
}

/// What scores of wins are counted down from: one more than the slowest win, so that this
/// one still has a score above 0, which is a draw.
const ABOVE_SLOWEST_WIN: i8 = Cell::COUNT as i8 + 1;

impl Score {
    /// Neither side can force a win.
    pub const DRAW: Self = Self(0);

    /// The best score there is: the win with the 7th piece, the first that can win.
    const BEST: Self = Self::win(7);

    /// How many numbers [`to_index`](Self::to_index) uses.
    pub(crate) const INDEX_COUNT: u64 = 2 * Self::BEST.0 as u64 + 1;

    /// A win that leaves `pieces` pieces on the board.
    #[inline]
    pub(crate) const fn win(pieces: usize) -> Self {
        Self(ABOVE_SLOWEST_WIN - pieces as i8)
    }

    /// A win that would leave `pieces` pieces on the board, or a draw if the board does
    /// not have so many cells.
    #[inline]
    pub(crate) const fn win_or_draw(pieces: usize) -> Self {
        if pieces > Cell::COUNT {
            Self::DRAW
        } else {
            Self::win(pieces)
        }
    }

    /// The score of `position` for the side to move if the game is over.
    pub(crate) fn of_finished(position: &Position) -> Option<Self> {
        match position.outcome()? {
            // Only the side that has just moved can have won.
            Outcome::Win(_) => Some(-Self::win(position.piece_count())),
            Outcome::Draw => Some(Self::DRAW),
        }
    }

    /// Whether the side wins.
    #[inline]
    pub const fn is_win(self) -> bool {
        self.0 > 0
    }

    /// Whether the side loses.
    #[inline]
    pub const fn is_loss(self) -> bool {
        self.0 < 0
    }

    /// The number of pieces on the board at the end of the game.
    #[inline]
    pub const fn final_pieces(self) -> usize {
        if self.0 == 0 {
            Cell::COUNT
        } else {
            (ABOVE_SLOWEST_WIN - self.0.abs()) as usize
        }
    }

    /// How the game ends for the side to move in `position`, if this is its score there.
    pub fn forced_result(self, position: &Position) -> ForcedResult {
        let pieces = position.piece_count();
        if self.is_win() {
            ForcedResult::win(pieces, self.final_pieces())
        } else if self.is_loss() {
            ForcedResult::loss(pieces, self.final_pieces())
        } else {
            ForcedResult::Draw {}
        }
    }

    /// The next higher score.
    #[inline]
    pub(crate) const fn next_higher(self) -> Self {
        Self(self.0 + 1)
    }

    /// The next lower score.
    #[inline]
    pub(crate) const fn next_lower(self) -> Self {
        Self(self.0 - 1)
    }

    /// The score as a number from 0 to [`INDEX_COUNT`](Self::INDEX_COUNT) - 1.
    #[inline]
    pub(crate) const fn to_index(self) -> u64 {
        (self.0 + Self::BEST.0) as u64
    }

    /// The score that [`to_index`](Self::to_index) turns into `index`.
    #[inline]
    pub(crate) const fn from_index(index: u64) -> Self {
        Self(index as i8 - Self::BEST.0)
    }
}

impl Neg for Score {
    type Output = Self;

    #[inline]
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

#[cfg(test)]
mod tests {
    use c4_test_positions::position;

    use super::*;

    #[test]
    fn the_winners_pieces_are_counted_from_the_position() {
        // With 22 pieces: X wins with the next one, or O with the one after, or later.
        let position = position("6477353636445377121212");
        for (number, expected) in [
            (20, ForcedResult::Win { moves: 1 }),
            (18, ForcedResult::Win { moves: 2 }),
            (-19, ForcedResult::Loss { moves: 1 }),
            (-17, ForcedResult::Loss { moves: 2 }),
            (0, ForcedResult::Draw {}),
        ] {
            let score = Score::try_from(number).unwrap();
            assert_eq!(score.forced_result(&position), expected, "{number}");
        }
    }

    #[test]
    fn scores_are_ordered_from_a_quick_loss_to_a_quick_win() {
        let ordered = [
            -Score::win(7),
            -Score::win(42),
            Score::DRAW,
            Score::win(42),
            Score::win(41),
            Score::win(7),
        ];
        assert!(ordered.is_sorted_by(|a, b| a < b), "{ordered:?}");
    }

    #[test]
    fn a_score_tells_who_wins_and_with_how_many_pieces() {
        let win = Score::win(9);
        assert!(win.is_win() && !win.is_loss());
        assert!((-win).is_loss() && !(-win).is_win());
        assert_eq!((win.final_pieces(), (-win).final_pieces()), (9, 9));
        assert!(!Score::DRAW.is_win() && !Score::DRAW.is_loss());
        assert_eq!(Score::DRAW.final_pieces(), 42);
    }

    #[test]
    fn a_score_is_a_number_in_json() {
        for (score, json) in [
            (Score::DRAW, "0"),
            (Score::win(7), "36"),
            (-Score::win(42), "-1"),
        ] {
            assert_eq!(serde_json::to_string(&score).unwrap(), json);
            assert_eq!(serde_json::from_str::<Score>(json).unwrap(), score);
        }
    }

    #[test]
    fn numbers_beyond_the_best_scores_are_not_read() {
        for json in ["37", "-37", "127", "1000", "1.5"] {
            assert!(serde_json::from_str::<Score>(json).is_err(), "{json}");
        }
        assert_eq!(
            serde_json::from_str::<Score>("-36").unwrap(),
            -Score::win(7)
        );
    }

    #[test]
    fn a_win_beyond_the_last_cell_is_a_draw() {
        assert_eq!(Score::win_or_draw(42), Score::win(42));
        assert_eq!(Score::win_or_draw(43), Score::DRAW);
    }

    #[test]
    fn every_index_leads_back_to_its_score() {
        for index in 0..Score::INDEX_COUNT {
            assert_eq!(Score::from_index(index).to_index(), index);
        }
        assert_eq!((-Score::win(7)).to_index(), 0);
        assert_eq!(Score::win(7).to_index(), Score::INDEX_COUNT - 1);
    }
}
