use std::time::Duration;

use c4_built_in::BuiltInPlayer;
use c4_core::{Move, Rules};
use c4_players::{Game, Player, PlayerError, SearchLimits, SearchReport};

use crate::subprocess::SubprocessPlayer;

/// Builds a player from a command-line spec:
///
/// - the name of a [`BuiltInPlayer`], optionally with a seed as in `random:7`;
///   without one, `default_seed` is used;
/// - `cmd:<command line>`, an engine subprocess. The line is split
///   into words as a shell does it, so an argument with spaces
///   or backslashes needs quotes.
///
/// A built-in player is named `kind:seed` with the seed it was actually given
/// (`random` with a default seed of 9 is `random:9`), so that a log says how to
/// reproduce the whole series. A single game also depends on those before it,
/// because its players go on drawing random numbers. A subprocess is named by its
/// whole spec.
///
/// `reply_timeout` applies to a subprocess only. It bounds the handshake and
/// each command that does no searching, except that getting ready for a new game
/// gets at least a minute. A `choose` may take the move time plus
/// `reply_timeout`; if there is no move time, `choose` is not limited at all, and
/// a subprocess that never answers hangs the match. A subprocess that fails
/// returns [`PlayerError::Failed`] from then on.
pub fn player_from_spec(
    spec: &str,
    default_seed: u64,
    reply_timeout: Duration,
) -> Result<Box<dyn Player>, String> {
    if let Some(line) = spec.strip_prefix("cmd:") {
        let words = shlex::split(line)
            .ok_or("the command of `cmd:` has an open quote or ends in a backslash")?;
        let (program, args) = words.split_first().ok_or("`cmd:` needs a command")?;
        let player = SubprocessPlayer::spawn(spec.to_owned(), program, args, reply_timeout)?;
        return Ok(Box::new(player));
    }
    let (kind, seed) = match spec.split_once(':') {
        Some((kind, seed)) => {
            let seed = seed
                .parse()
                .map_err(|_| format!("invalid seed in {spec:?}: expected an integer"))?;
            (kind, seed)
        }
        None => (spec, default_seed),
    };
    let built_in = BuiltInPlayer::from_name(kind).ok_or_else(|| {
        let names: Vec<_> = BuiltInPlayer::all().iter().map(|p| p.name()).collect();
        format!(
            "unknown player {spec:?}: expected {} or cmd:<command>",
            names.join(", ")
        )
    })?;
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

    fn new_game(&mut self, rules: Rules) -> Result<(), PlayerError> {
        self.player.new_game(rules)
    }

    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError> {
        self.player.choose_move(game, limits)
    }

    fn last_search(&self) -> Option<SearchReport> {
        self.player.last_search()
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
            ("perfect:3", "perfect:3"),
            ("easy", "easy:1"),
            ("medium", "medium:1"),
            ("hard:2", "hard:2"),
        ] {
            let player = player_from_spec(spec, 1, TIMEOUT).unwrap();
            assert_eq!(player.name(), name);
        }
    }

    #[test]
    fn the_seed_reaches_the_player() {
        let game = Game::new(Rules::BRITISH_SQUARES);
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
    fn a_built_in_player_that_searches_reports_what_it_found() {
        let mut player = player_from_spec("easy", 0, TIMEOUT).unwrap();
        let game = Game::new(Rules::BRITISH_SQUARES);
        player.choose_move(&game, &SearchLimits::default()).unwrap();
        assert!(player.last_search().is_some());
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
        ] {
            assert!(player_from_spec(spec, 0, TIMEOUT).is_err(), "{spec:?}");
        }
    }
}
