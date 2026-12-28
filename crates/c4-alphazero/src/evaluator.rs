//! What a tree search asks a neural net.

use c4_core::{Column, Position};

/// Judges positions for a tree search. Usually a neural net does.
pub trait Evaluator {
    /// Why it could not judge them.
    type Error;

    /// Judges `positions`, in which the game is not over, and returns a judgment for each,
    /// in the same order. A net does this much faster for many positions at once than one
    /// by one.
    fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, Self::Error>;
}

/// What an [`Evaluator`] thinks of a position, for the side to move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Judgment {
    /// How promising each move looks, column by column from the left. A softmax over the
    /// legal moves turns these numbers into probabilities. Those of full columns are
    /// ignored.
    pub policy_logits: [f32; Column::COUNT],
    /// How the game will probably end, from -1 for a sure loss to 1 for a sure win.
    pub value: f32,
}

#[cfg(test)]
pub(crate) mod test_evaluators {
    //! Evaluators for the tests, which don't need a net.

    use std::convert::Infallible;

    use super::*;

    /// Judges each position with a function.
    pub(crate) struct JudgeWith<F>(pub(crate) F);

    impl<F: FnMut(&Position) -> Judgment> Evaluator for JudgeWith<F> {
        type Error = Infallible;

        fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, Infallible> {
            Ok(positions.iter().map(&mut self.0).collect())
        }
    }

    /// Finds all moves equally promising, and expects a draw.
    pub(crate) fn no_idea(_: &Position) -> Judgment {
        Judgment {
            policy_logits: [0.0; Column::COUNT],
            value: 0.0,
        }
    }
}
