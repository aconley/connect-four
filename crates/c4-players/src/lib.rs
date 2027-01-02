//! Game records and players for Connect 4.
//!
//! [`Game`] records a game as it is played. A [`Player`] chooses moves for a
//! game; [`RandomPlayer`] and [`GreedyPlayer`] are the simple ones, and
//! stronger searching players implement the same trait. With its move, a player may
//! say what it thinks of the position: an [`Evaluation`].

mod deadline;
mod evaluation;
mod game;
mod greedy;
mod player;
mod random;

pub use deadline::Deadline;
pub use evaluation::{ChosenMove, Evaluation, ForcedResult, Percent, PercentTooHigh};
pub use game::{Game, ParseGameError};
pub use greedy::GreedyPlayer;
pub use player::{Player, PlayerError, SearchLimits};
pub use random::{RandomPlayer, random_game};
