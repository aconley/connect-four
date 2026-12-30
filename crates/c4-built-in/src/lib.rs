//! The players that need nothing but a name and a seed, so that every program can
//! offer them: the engine and the referee.
//!
//! This is the only list of them. A player that needs more, such as one with a
//! neural net, is not here.

use c4_players::{GreedyPlayer, Player, RandomPlayer};
use c4_search::{AlphaBetaPlayer, Lookahead};
use c4_solver::PerfectPlayer;
use clap::ValueEnum;
use strum::EnumMessage;

/// A player that can be chosen by its name alone. The help of the command line and the
/// page show the descriptions below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, strum::IntoStaticStr, EnumMessage)]
#[strum(serialize_all = "lowercase")]
pub enum BuiltInPlayer {
    /// Looks only at its own next move, and at whether it lets either side win soon.
    Easy,
    /// Looks five moves ahead, counting both sides.
    Medium,
    /// Looks as far ahead as the time allows.
    Hard,
    /// Never gives anything away. Some of its early moves take seconds.
    Perfect,
    /// Wins if it can, stops the opponent from winning at once, and otherwise
    /// plays near the center.
    Greedy,
    /// Plays any legal move at random.
    Random,
}

impl BuiltInPlayer {
    /// All of them, in the order in which to offer them to a person.
    pub fn all() -> &'static [Self] {
        Self::value_variants()
    }

    /// The player called `name`, such as `greedy`, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::from_str(name, false).ok()
    }

    /// What people call it: a lowercase word.
    pub fn name(self) -> &'static str {
        self.into()
    }

    /// What it does, in a sentence or two for the person who chooses a player.
    pub fn description(self) -> String {
        let comment = self
            .get_documentation()
            .expect("every variant has a comment");
        // The comment above the variant, whose line breaks mean nothing.
        comment.lines().collect::<Vec<_>>().join(" ")
    }

    /// All the names, separated by commas, for a message or a help text.
    pub fn all_names() -> String {
        let names: Vec<_> = Self::all().iter().map(|player| player.name()).collect();
        names.join(", ")
    }

    /// Builds the player, whose random choices are determined by `seed`.
    pub fn build(self, seed: u64) -> Box<dyn Player> {
        let alpha_beta = |lookahead| -> Box<dyn Player> {
            Box::new(AlphaBetaPlayer::new(self.name(), lookahead, seed))
        };
        match self {
            Self::Easy => alpha_beta(Lookahead::Plies(1)),
            Self::Medium => alpha_beta(Lookahead::Plies(5)),
            Self::Hard => alpha_beta(Lookahead::Unlimited),
            Self::Perfect => Box::new(PerfectPlayer::new(seed)),
            Self::Greedy => Box::new(GreedyPlayer::new(seed)),
            Self::Random => Box::new(RandomPlayer::new(seed)),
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
    fn every_player_has_a_description() {
        for player in BuiltInPlayer::all() {
            assert!(player.description().ends_with('.'), "{player:?}");
        }
        assert_eq!(
            BuiltInPlayer::Greedy.description(),
            "Wins if it can, stops the opponent from winning at once, and otherwise plays \
             near the center."
        );
    }

    #[test]
    fn the_command_line_uses_the_same_names() {
        for player in BuiltInPlayer::all() {
            let value = player.to_possible_value().unwrap();
            assert_eq!(value.get_name(), player.name());
        }
    }
}
