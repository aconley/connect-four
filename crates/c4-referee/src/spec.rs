use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use c4_built_in::BuiltInPlayer;
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};

use crate::subprocess::SubprocessPlayer;

/// Why [`player_from_spec`] could not build a player.
#[derive(Debug, thiserror::Error)]
pub enum SpecError {
    /// The command line of `cmd:` cannot be split into words.
    #[error("the command of `cmd:` has an open quote or ends in a backslash")]
    UnsplittableCommand,
    /// Nothing follows `cmd:`.
    #[error("`cmd:` needs a command")]
    MissingCommand,
    /// The name in front of `=cmd:` is empty or has a colon. Holds the name.
    #[error("invalid name {0:?} before `=cmd:`: it can't be empty or have a colon in it")]
    InvalidName(String),
    /// What follows the colon is not a seed. Holds the spec.
    #[error("invalid seed in {0:?}: expected a whole number from 0")]
    InvalidSeed(String),
    /// No built-in player has this name. Holds the spec.
    #[error("unknown player {0:?}: expected {names} or [NAME=]cmd:<command>", names = BuiltInPlayer::all_names())]
    UnknownPlayer(String),
    /// The engine subprocess did not start or failed the handshake. Holds the
    /// reason.
    #[error("{0}")]
    Engine(String),
}

/// Builds a player from a command-line spec:
///
/// - the name of a [`BuiltInPlayer`], optionally with a seed as in `random:7`;
///   without one, `default_seed` is used;
/// - `cmd:<command line>`, an engine subprocess. The line is split
///   into words as a shell does it, so an argument with spaces
///   or backslashes needs quotes;
/// - `<name>=cmd:<command line>`, the same under a name that fits in a table.
///
/// A built-in player is named `kind:seed` with the seed it was actually given
/// (`random` with a default seed of 9 is `random:9`), so that a log says which
/// seed each player had. A game also depends on those before it, because the
/// players go on drawing random numbers. A subprocess without a name is named by its whole
/// spec.
///
/// `reply_timeout` applies to a subprocess only. It bounds the handshake and
/// getting ready for a new game. A `choose` may take the move time plus
/// `reply_timeout`; if there is no move time, `choose` is not limited at all, and
/// a subprocess that never answers hangs the match. A subprocess that fails
/// returns [`PlayerError::Failed`] from then on.
pub fn player_from_spec(
    spec: &str,
    default_seed: u64,
    reply_timeout: Duration,
) -> Result<Box<dyn Player>, SpecError> {
    // Without a name in front, a later `=cmd:` belongs to the command.
    let command = spec
        .strip_prefix("cmd:")
        .map(|line| (spec, line))
        .or_else(|| spec.split_once("=cmd:"));
    if let Some((name, line)) = command {
        if name.is_empty() || (name != spec && name.contains(':')) {
            return Err(SpecError::InvalidName(name.to_owned()));
        }
        let words = shlex::split(line).ok_or(SpecError::UnsplittableCommand)?;
        let (program, args) = words.split_first().ok_or(SpecError::MissingCommand)?;
        let player = SubprocessPlayer::spawn(name.to_owned(), program, args, reply_timeout)
            .map_err(SpecError::Engine)?;
        return Ok(Box::new(player));
    }
    let (kind, seed) = match spec.split_once(':') {
        Some((kind, seed)) => {
            let seed = seed
                .parse()
                .map_err(|_| SpecError::InvalidSeed(spec.to_owned()))?;
            (kind, seed)
        }
        None => (spec, default_seed),
    };
    let built_in =
        BuiltInPlayer::from_name(kind).ok_or_else(|| SpecError::UnknownPlayer(spec.to_owned()))?;
    Ok(Box::new(SeededPlayer {
        name: format!("{kind}:{seed}"),
        player: built_in.build(seed),
    }))
}

/// A built-in player renamed to include its seed; otherwise it passes every
/// call through.
struct SeededPlayer {
    name: String,
    player: Box<dyn Player>,
}

impl Player for SeededPlayer {
    fn name(&self) -> &str {
        &self.name
    }

    fn new_game(&mut self) -> Result<(), PlayerError> {
        self.player.new_game()
    }

    fn stop_when(&mut self, stop: Arc<AtomicBool>) {
        self.player.stop_when(stop);
    }

    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        self.player.choose_move(game, limits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    #[test]
    fn built_in_players_are_named_with_their_resolved_seed() {
        for (spec, name) in [
            ("random", "random:1"),
            ("greedy", "greedy:1"),
            ("random:7", "random:7"),
            ("greedy:0", "greedy:0"),
        ] {
            let player = player_from_spec(spec, 1, TIMEOUT).unwrap();
            assert_eq!(player.name(), name);
        }
    }

    #[test]
    fn the_seed_reaches_the_player() {
        let game = Game::new();
        let limits = SearchLimits::default();
        let first_move = |spec| {
            let mut player = player_from_spec(spec, 0, TIMEOUT).unwrap();
            player.choose_move(&game, &limits).unwrap()
        };
        let mut direct = BuiltInPlayer::Random.build(7);
        assert_eq!(
            first_move("random:7"),
            direct.choose_move(&game, &limits).unwrap()
        );
    }

    #[test]
    fn bad_specs_are_rejected_with_a_message() {
        for spec in [
            "",
            "chess",
            "random:x",
            "random:",
            "cmd:",
            "cmd:   ",
            "cmd:'open",
            "mine=cmd:",
            "mine=random",
        ] {
            assert!(player_from_spec(spec, 0, TIMEOUT).is_err(), "{spec:?}");
        }
    }

    #[test]
    fn a_bad_name_for_a_command_is_reported_as_such() {
        for spec in ["=cmd:true", "my:net=cmd:true"] {
            let error = player_from_spec(spec, 0, TIMEOUT).err().unwrap();
            assert!(matches!(error, SpecError::InvalidName(_)), "{error}");
        }
    }

    #[test]
    fn the_message_for_an_unknown_player_lists_the_choices() {
        let error = player_from_spec("chess", 0, TIMEOUT).err().unwrap();
        assert_eq!(
            error.to_string(),
            r#"unknown player "chess": expected easy, medium, hard, perfect, greedy, random or [NAME=]cmd:<command>"#
        );
    }
}
