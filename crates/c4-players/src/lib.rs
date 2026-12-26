//! Game records and players for Connect 4.
//!
//! [`Game`] records a game as it is played. A [`Player`] chooses moves for a
//! game; [`RandomPlayer`] and [`GreedyPlayer`] are the simple ones, and
//! stronger searching players implement the same trait. [`RulesPreset`] names the variants
//! on the command line.

mod game;
mod greedy;
mod player;
mod random;
mod rules_preset;

pub use game::Game;
pub use greedy::GreedyPlayer;
pub use player::{Player, PlayerError, Score, SearchLimits, SearchReport};
pub use random::RandomPlayer;
pub use rules_preset::RulesPreset;
