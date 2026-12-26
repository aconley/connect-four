//! Game records and players for Connect 4.
//!
//! [`Game`] records a game as it is played. A [`Player`] chooses moves for a
//! game; [`RandomPlayer`] and [`GreedyPlayer`] are the simple ones, and
//! stronger searching players implement the same trait.

mod game;
mod greedy;
mod player;
mod random;

pub use game::Game;
pub use greedy::GreedyPlayer;
pub use player::{Player, PlayerError, SearchLimits};
pub use random::RandomPlayer;
