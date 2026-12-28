//! What a position is worth to a side.

use std::ops::Neg;

use c4_core::Cell;
use c4_players::{Evaluation, ForcedResult};

/// What a position is worth to one of the sides. Higher is better for it, and the
/// other side's value of the same position is the negation.
///
/// There are two kinds:
///
/// - **Proven:** the side can force a win, or cannot avoid a loss. The value also
///   says how many pieces the board will hold at the end of the game. A sooner win
///   is better, and so is a later loss.
/// - **Not proven:** an estimate, in no particular unit. A draw is 0, whether it is
///   certain or not.
///
/// A win is counted from the start of the game rather than from the position, so a
/// value stays the same as it is passed up from one position to the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Value(i16);

/// What values of wins are counted down from. Each piece on the board at the end takes
/// off one, so that the search prefers the quicker of two wins: one with the 7th piece
/// is worth 9,993, and one with the 21st 9,979.
const WIN: i16 = 10_000;

impl Value {
    /// Below every value that a position can have. Its negation is above them all.
    pub(crate) const LOWEST: Self = Self(-WIN - 1);

    /// A draw.
    pub(crate) const DRAW: Self = Self(0);

    /// The highest estimate: just below the slowest win, which fills the board. The
    /// lowest estimate is its negation.
    pub(crate) const MAX_ESTIMATE: i16 = WIN - Cell::COUNT as i16 - 1;

    /// An estimate, limited to at most [`MAX_ESTIMATE`](Self::MAX_ESTIMATE) either way,
    /// so that it is never taken for a proven win or loss.
    #[inline]
    pub(crate) fn bounded_estimate(estimate: i16) -> Self {
        Self(estimate.clamp(-Self::MAX_ESTIMATE, Self::MAX_ESTIMATE))
    }

    /// A win that leaves `pieces` pieces on the board.
    #[inline]
    pub(crate) const fn win(pieces: usize) -> Self {
        Self(WIN - pieces as i16)
    }

    /// Whether this is a proven win or loss.
    #[inline]
    pub(crate) const fn is_decided(self) -> bool {
        self.0.abs() > Self::MAX_ESTIMATE
    }

    /// What this value says about a position with `pieces` pieces on the board, if it is
    /// the value of that position after a search `depth` plies ahead.
    pub(crate) fn evaluation(self, pieces: usize, depth: u8) -> Evaluation {
        if self.is_decided() {
            // Undoes `win`.
            let final_pieces = (WIN - self.0.abs()) as usize;
            let result = if self > Self::DRAW {
                ForcedResult::win(pieces, final_pieces)
            } else {
                ForcedResult::loss(pieces, final_pieces)
            };
            Evaluation::Certain(result)
        } else if self == Self::DRAW && usize::from(depth) == Cell::COUNT - pieces {
            // A search that reaches the last empty cell follows every line to the end of
            // the game, so it never asks the heuristic, and 0 can only mean a draw.
            Evaluation::Certain(ForcedResult::Draw {})
        } else {
            Evaluation::Estimate {
                score: i32::from(self.0),
                depth: u32::from(depth),
            }
        }
    }
}

impl Neg for Value {
    type Output = Self;

    #[inline]
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_ordered_from_a_quick_loss_to_a_quick_win() {
        let ordered = [
            Value::LOWEST,
            -Value::win(7),
            -Value::win(Cell::COUNT),
            Value::bounded_estimate(i16::MIN),
            Value::DRAW,
            Value::bounded_estimate(i16::MAX),
            Value::win(Cell::COUNT),
            Value::win(7),
            -Value::LOWEST,
        ];
        assert!(ordered.is_sorted_by(|a, b| a < b), "{ordered:?}");
    }

    #[test]
    fn a_decided_value_is_a_certain_win_or_loss() {
        let certain = Evaluation::Certain;
        // With 6 pieces, the 7th wins, or the 8th loses.
        assert_eq!(
            Value::win(7).evaluation(6, 1),
            certain(ForcedResult::Win { moves: 1 })
        );
        assert_eq!(
            (-Value::win(8)).evaluation(6, 1),
            certain(ForcedResult::Loss { moves: 1 })
        );
    }

    #[test]
    fn a_draw_is_certain_only_if_the_search_reached_the_last_cell() {
        assert_eq!(
            Value::DRAW.evaluation(38, 4),
            Evaluation::Certain(ForcedResult::Draw {})
        );
        assert_eq!(
            Value::DRAW.evaluation(38, 3),
            Evaluation::Estimate { score: 0, depth: 3 }
        );
        // Other estimates stay estimates however far the search looked.
        assert_eq!(
            Value::bounded_estimate(5).evaluation(38, 4),
            Evaluation::Estimate { score: 5, depth: 4 }
        );
    }

    #[test]
    fn only_wins_and_losses_are_decided() {
        assert!(Value::win(Cell::COUNT).is_decided());
        assert!((-Value::win(7)).is_decided());
        assert!(!Value::DRAW.is_decided());
        assert!(!Value::bounded_estimate(i16::MAX).is_decided());
        assert!(!Value::bounded_estimate(i16::MIN).is_decided());
    }
}
