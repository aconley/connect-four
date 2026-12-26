//! The players that need nothing but a name and a seed, so that every program can
//! offer them: the engine, the referee and the server.
//!
//! This is the only list of them. A player that needs more, such as `alphazero` with
//! its net, is not here.

use c4_oracle::PerfectPlayer;
use c4_players::{GreedyPlayer, Player, RandomPlayer};
use c4_search::{AlphaBetaPlayer, Level};
use clap::ValueEnum;

/// A player that can be chosen by its name alone. The help of the command line shows
/// the descriptions below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, strum::IntoStaticStr)]
#[strum(serialize_all = "lowercase")]
pub enum BuiltInPlayer {
    /// Searches, looking only at its own next move.
    Easy,
    /// Searches five moves ahead, counting both sides'.
    Medium,
    /// Searches as far ahead as the time allows, usually to the end of the game.
    Hard,
    /// Leaves the opponent the fewest legal placements.
    Greedy,
    /// Picks a uniformly random legal move.
    Random,
    /// Never gives a point away: looks moves up in the solved game. Solves it
    /// when a game starts, which takes about ten seconds for Connect 4.
    Perfect,
}

impl BuiltInPlayer {
    /// All of them, in the order in which to offer them to a person.
    pub fn all() -> &'static [Self] {
        Self::value_variants()
    }

    /// The player called `name`, such as `easy`, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::from_str(name, false).ok()
    }

    /// What people call it: a lowercase word.
    pub fn name(self) -> &'static str {
        self.into()
    }

    /// Builds the player, whose random choices are determined by `seed`.
    pub fn build(self, seed: u64) -> Box<dyn Player> {
        match self {
            Self::Easy => Box::new(AlphaBetaPlayer::new(Level::Easy, seed)),
            Self::Medium => Box::new(AlphaBetaPlayer::new(Level::Medium, seed)),
            Self::Hard => Box::new(AlphaBetaPlayer::new(Level::Hard, seed)),
            Self::Greedy => Box::new(GreedyPlayer::new(seed)),
            Self::Random => Box::new(RandomPlayer::new(seed)),
            Self::Perfect => Box::new(PerfectPlayer::new(seed)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_leads_back_to_its_player() {
        for &player in BuiltInPlayer::all() {
            assert_eq!(BuiltInPlayer::from_name(player.name()), Some(player));
            assert_eq!(player.build(0).name(), player.name());
        }
        assert_eq!(BuiltInPlayer::from_name("chess"), None);
        assert_eq!(BuiltInPlayer::from_name("Easy"), None);
    }

    #[test]
    fn the_command_line_uses_the_same_names() {
        for player in BuiltInPlayer::all() {
            let value = player.to_possible_value().unwrap();
            assert_eq!(value.get_name(), player.name());
        }
    }
}
