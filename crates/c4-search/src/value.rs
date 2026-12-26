//! What a position is worth to a side.

use std::ops::Neg;

use c4_core::Cell;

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
    fn only_wins_and_losses_are_decided() {
        assert!(Value::win(Cell::COUNT).is_decided());
        assert!((-Value::win(7)).is_decided());
        assert!(!Value::DRAW.is_decided());
        assert!(!Value::bounded_estimate(i16::MAX).is_decided());
        assert!(!Value::bounded_estimate(i16::MIN).is_decided());
    }
}
