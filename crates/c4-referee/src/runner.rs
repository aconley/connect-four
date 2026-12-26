use std::time::Instant;

use c4_core::{Move, Outcome, Rules, Side};
use c4_players::{Game, Player, PlayerError, SearchLimits};
use serde::{Deserialize, Serialize};

/// Why a game ended. Prints as `normal`, `resigned`, `illegal-move` or
/// `player-failure`, as in the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display, Serialize, Deserialize)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Termination {
    /// Neither side could place a piece.
    Normal,
    /// A side resigned and lost.
    Resigned,
    /// A side played an illegal move and lost.
    IllegalMove,
    /// A side's player failed (crashed, timed out, sent garbage, or chose no
    /// move while the game was going on) and lost.
    PlayerFailure,
}

/// Everything known about one finished game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRecord {
    /// The name of the player who moved first.
    pub first: String,
    /// The name of the player who moved second.
    pub second: String,
    /// The rules the game was played under.
    pub rules: Rules,
    /// The search limits every move was asked to respect.
    pub limits: SearchLimits,
    /// The legal moves played, oldest first, passes included. An illegal
    /// move that ended the game is not here; see `reason`.
    pub moves: Vec<Move>,
    /// The time each move in `moves` took to choose, in microseconds.
    pub move_micros: Vec<u64>,
    /// The winning side, or `None` for a draw.
    pub winner: Option<Side>,
    /// The final margin (first minus second minus komi), for a game that
    /// ended normally.
    pub margin: Option<i16>,
    /// How the game ended.
    pub termination: Termination,
    /// For a game that did not end normally, what happened.
    pub reason: Option<String>,
}

/// Plays one game of `rules`, checking every move, and returns the record.
/// Both players are told `new_game(rules)` first.
///
/// A side loses at once if its player resigns ([`Termination::Resigned`]),
/// plays an illegal move ([`Termination::IllegalMove`]), or fails or returns
/// no move while the game is going on ([`Termination::PlayerFailure`]).
pub fn play_game<'a>(
    first: &'a mut dyn Player,
    second: &'a mut dyn Player,
    rules: Rules,
    limits: &SearchLimits,
) -> GameRecord {
    let names = [first.name().to_owned(), second.name().to_owned()];
    let mut game = Game::new(rules);
    let mut move_micros = Vec::new();
    let result = play_to_the_end([first, second], &mut game, limits, &mut move_micros);

    let [first, second] = names;
    let record = GameRecord {
        first,
        second,
        rules,
        limits: *limits,
        moves: game.moves().to_vec(),
        move_micros,
        winner: None,
        margin: None,
        termination: Termination::Normal,
        reason: None,
    };
    match result {
        Ok(()) => GameRecord {
            winner: match game.outcome() {
                Some(Outcome::Win(side)) => Some(side),
                _ => None,
            },
            margin: Some(game.position().margin()),
            ..record
        },
        Err(forfeit) => GameRecord {
            winner: Some(forfeit.loser.other()),
            termination: forfeit.termination,
            reason: Some(forfeit.reason),
            ..record
        },
    }
}

/// Plays `game`, which has just begun, until it is over or a side forfeits it. Adds the
/// time that each legal move took to `move_micros`.
fn play_to_the_end(
    players: [&mut dyn Player; 2],
    game: &mut Game,
    limits: &SearchLimits,
    move_micros: &mut Vec<u64>,
) -> Result<(), Forfeit> {
    for side in [Side::First, Side::Second] {
        players[side as usize]
            .new_game(game.rules())
            .map_err(|error| Forfeit::by_error(side, error, "before the game"))?;
    }
    while !game.is_over() {
        let side = game.position().to_move();
        let when = format!("at move {}", game.moves().len() + 1);
        let start = Instant::now();
        let choice = players[side as usize].choose_move(game, limits);
        let time = start.elapsed();
        let mv = choice
            .map_err(|error| Forfeit::by_error(side, error, &when))?
            .ok_or_else(|| Forfeit {
                loser: side,
                termination: Termination::PlayerFailure,
                reason: format!("chose no move {when}, but the game is not over"),
            })?;
        game.play(mv).map_err(|_| Forfeit {
            loser: side,
            termination: Termination::IllegalMove,
            reason: format!("illegal move {mv} {when}"),
        })?;
        move_micros.push(time.as_micros() as u64);
    }
    Ok(())
}

/// The end of a game that a side lost without playing it to the end.
struct Forfeit {
    loser: Side,
    termination: Termination,
    reason: String,
}

impl Forfeit {
    /// The forfeit of a side whose player returned `error`. `when` says at what point, for
    /// the reason.
    fn by_error(loser: Side, error: PlayerError, when: &str) -> Self {
        let (termination, reason) = match error {
            PlayerError::Resigned => (Termination::Resigned, format!("resigned {when}")),
            PlayerError::Failed(reason) => (Termination::PlayerFailure, reason),
        };
        Self {
            loser,
            termination,
            reason,
        }
    }
}

/// One player's results over a series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tally {
    /// The player's name.
    pub name: String,
    /// Games won.
    pub wins: u32,
    /// Games drawn.
    pub draws: u32,
    /// Games lost.
    pub losses: u32,
}

impl Tally {
    /// The tally of a player that has not played yet.
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            wins: 0,
            draws: 0,
            losses: 0,
        }
    }

    /// Adds the games of `other`, another tally of the same player.
    pub(crate) fn add(&mut self, other: &Self) {
        self.wins += other.wins;
        self.draws += other.draws;
        self.losses += other.losses;
    }
}

/// Plays `games` games between `a` and `b`, with `a` moving first in the
/// even-numbered ones (counting from 0) and `b` in the odd ones. Calls
/// `on_game` with each record as it finishes and the side that `a` played, and
/// returns the tallies for `a` and `b`.
///
/// A subprocess player that fails forfeits that game and, since it is dead,
/// every remaining game too: the failures show up as
/// [`Termination::PlayerFailure`] records. A player that resigns loses only
/// that game.
///
/// The runner adds no randomness of its own: seed the players when
/// building them, and the series is reproducible.
pub fn run_series<'a>(
    a: &'a mut dyn Player,
    b: &'a mut dyn Player,
    games: u32,
    rules: Rules,
    limits: &SearchLimits,
    mut on_game: impl FnMut(&GameRecord, Side),
) -> [Tally; 2] {
    let mut tallies = [Tally::new(a.name()), Tally::new(b.name())];
    for game in 0..games {
        let (a_side, record) = if game % 2 == 0 {
            (Side::First, play_game(a, b, rules, limits))
        } else {
            (Side::Second, play_game(b, a, rules, limits))
        };
        on_game(&record, a_side);
        match record.winner {
            None => tallies.iter_mut().for_each(|t| t.draws += 1),
            Some(side) => {
                let winner = usize::from(side != a_side);
                tallies[winner].wins += 1;
                tallies[1 - winner].losses += 1;
            }
        }
    }
    tallies
}
