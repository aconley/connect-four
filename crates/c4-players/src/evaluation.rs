//! What a player thinks of the position it moves in, sent along with its move.

use c4_core::Column;
use serde::{Deserialize, Serialize};

/// How a game ends for one side if nobody makes a mistake from here on.
///
/// `moves` is how many more pieces the winner drops, including the winning one. In
/// JSON, such as `{"result":"win","moves":4}` or `{"result":"draw"}`.
// `Draw` has braces, because without them serde ignores unknown fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
pub enum ForcedResult {
    /// The side wins.
    Win {
        /// How many more pieces it drops, including the winning one.
        moves: usize,
    },
    /// Neither side can force a win.
    Draw {},
    /// The side loses.
    Loss {
        /// How many more pieces the opponent drops, including the winning one.
        moves: usize,
    },
}

// The sides take turns, so the winner's pieces are every second one of those that are
// still to come: from the next one for the side to move, and from the one after that
// for its opponent.
impl ForcedResult {
    /// The side to move wins the game, which has `pieces` pieces on the board now and
    /// will have `final_pieces` at its end.
    #[inline]
    pub fn win(pieces: usize, final_pieces: usize) -> Self {
        let moves = (final_pieces - pieces).div_ceil(2);
        Self::Win { moves }
    }

    /// The side to move loses the game, which has `pieces` pieces on the board now and
    /// will have `final_pieces` at its end.
    #[inline]
    pub fn loss(pieces: usize, final_pieces: usize) -> Self {
        let moves = (final_pieces - pieces) / 2;
        Self::Loss { moves }
    }
}

/// A whole number from 0 to 100, which is all that can be read from JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8")]
pub struct Percent(u8);

impl Percent {
    /// The percentage closest to `share`, where 1 is the whole. Less than nothing counts as 0
    /// and more than the whole as 100, since rounding errors can lead there.
    pub fn from_share(share: f32) -> Self {
        Self((share.clamp(0.0, 1.0) * 100.0).round() as u8)
    }
}

/// The number is not a [`Percent`], because it is above 100. Holds the number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0} is more than 100 percent")]
pub struct PercentTooHigh(u8);

impl TryFrom<u8> for Percent {
    type Error = PercentTooHigh;

    fn try_from(number: u8) -> Result<Self, PercentTooHigh> {
        if number > 100 {
            return Err(PercentTooHigh(number));
        }
        Ok(Self(number))
    }
}

/// What a player thinks of the position it moves in, for its own side.
///
/// In JSON, such as `{"kind":"certain","result":"win","moves":4}`,
/// `{"kind":"estimate","score":35,"depth":14}` or
/// `{"kind":"expected_score","percent":72}`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Evaluation {
    /// The player does not say, for example because it does not judge positions.
    #[default]
    NotGiven,
    /// The player is certain how the game ends. Unless it plays perfectly, the end may
    /// take fewer moves than it says, if it has not found the quickest win.
    Certain(ForcedResult),
    /// The player only estimates.
    Estimate {
        /// Higher is better for the player. It is in no particular unit.
        score: i32,
        /// How far the player looked ahead, in plies (one side's turn each).
        depth: u32,
    },
    /// The player expects this share of the points on average, if a win counts as one point,
    /// a draw as half and a loss as none.
    ExpectedScore {
        /// From 0 for a sure loss to 100 for a sure win. An even position has 50.
        percent: Percent,
    },
}

impl Evaluation {
    /// Whether the player has said nothing.
    fn is_not_given(&self) -> bool {
        *self == Self::NotGiven
    }
}

/// The move that a player chose, and what it thinks of the position.
///
/// In JSON, such as `{"column":"4"}`, with an `evaluation` if the player gave one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenMove {
    /// The column to drop a piece into.
    pub column: Column,
    /// What the player thought when it chose the move.
    #[serde(default, skip_serializing_if = "Evaluation::is_not_given")]
    pub evaluation: Evaluation,
}

impl ChosenMove {
    /// The move of a player that does not judge positions.
    #[inline]
    pub fn without_evaluation(column: Column) -> Self {
        Self {
            column,
            evaluation: Evaluation::NotGiven,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A move in column 4 with `evaluation`.
    fn chosen(evaluation: Evaluation) -> ChosenMove {
        ChosenMove {
            column: "4".parse().unwrap(),
            evaluation,
        }
    }

    #[test]
    fn each_kind_of_evaluation_is_written_and_read_back() {
        for (evaluation, json) in [
            (
                Evaluation::Certain(ForcedResult::Win { moves: 4 }),
                r#"{"column":"4","evaluation":{"kind":"certain","result":"win","moves":4}}"#,
            ),
            (
                Evaluation::Certain(ForcedResult::Draw {}),
                r#"{"column":"4","evaluation":{"kind":"certain","result":"draw"}}"#,
            ),
            (
                Evaluation::Certain(ForcedResult::Loss { moves: 7 }),
                r#"{"column":"4","evaluation":{"kind":"certain","result":"loss","moves":7}}"#,
            ),
            (
                Evaluation::Estimate {
                    score: -35,
                    depth: 14,
                },
                r#"{"column":"4","evaluation":{"kind":"estimate","score":-35,"depth":14}}"#,
            ),
            (
                Evaluation::ExpectedScore {
                    percent: Percent(72),
                },
                r#"{"column":"4","evaluation":{"kind":"expected_score","percent":72}}"#,
            ),
        ] {
            let chosen = chosen(evaluation);
            assert_eq!(serde_json::to_string(&chosen).unwrap(), json);
            assert_eq!(serde_json::from_str::<ChosenMove>(json).unwrap(), chosen);
        }
    }

    #[test]
    fn an_evaluation_that_is_not_given_is_left_out() {
        let chosen = chosen(Evaluation::NotGiven);
        let json = r#"{"column":"4"}"#;
        assert_eq!(serde_json::to_string(&chosen).unwrap(), json);
        assert_eq!(serde_json::from_str::<ChosenMove>(json).unwrap(), chosen);
    }

    #[test]
    fn unknown_fields_of_moves_and_evaluations_are_rejected() {
        for json in [
            r#"{"column":"4","score":1}"#,
            r#"{"column":"4","evaluation":{"kind":"certain","result":"draw","moves":1}}"#,
            r#"{"column":"4","evaluation":{"kind":"expected_score","percent":50,"depth":1}}"#,
            r#"{"column":"4","evaluation":{"kind":"estimate","score":1,"depth":2,"moves":1}}"#,
        ] {
            assert!(serde_json::from_str::<ChosenMove>(json).is_err(), "{json}");
        }
    }

    #[test]
    fn a_share_is_rounded_to_a_percentage() {
        let percents = [0.0, 0.25, 0.724, 1.0].map(Percent::from_share);
        assert_eq!(percents, [0, 25, 72, 100].map(Percent));
        assert_eq!(
            [-0.001, 1.001].map(Percent::from_share),
            [0, 100].map(Percent)
        );
    }

    #[test]
    fn a_percentage_above_100_is_rejected() {
        assert_eq!(
            serde_json::from_str::<Percent>("100").unwrap(),
            Percent(100)
        );
        assert!(serde_json::from_str::<Percent>("101").is_err());
        assert!(serde_json::from_str::<Percent>("-1").is_err());
    }

    #[test]
    fn a_win_is_counted_in_the_pieces_of_the_side_to_move() {
        // With the next piece, and with the one after the opponent's.
        assert_eq!(ForcedResult::win(6, 7), ForcedResult::Win { moves: 1 });
        assert_eq!(ForcedResult::win(6, 9), ForcedResult::Win { moves: 2 });
    }

    #[test]
    fn a_loss_is_counted_in_the_pieces_of_the_opponent() {
        // To the opponent's next piece, and to the one after that.
        assert_eq!(ForcedResult::loss(6, 8), ForcedResult::Loss { moves: 1 });
        assert_eq!(ForcedResult::loss(6, 10), ForcedResult::Loss { moves: 2 });
    }
}
