use c4_core::{Column, Outcome, Side};
use c4_players::{Game, Player, PlayerError, SearchLimits};
use serde::Serialize;

/// Why a game ended. Prints as `normal`, `resigned`, `illegal-move` or
/// `player-failure`, as in the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::Display, Serialize)]
#[strum(serialize_all = "kebab-case")]
#[serde(rename_all = "kebab-case")]
pub enum Termination {
    /// A side made four in a line, or the board filled up.
    Normal,
    /// A side resigned and lost.
    Resigned,
    /// A side played an illegal move and lost.
    IllegalMove,
    /// A side's player failed (crashed, timed out, sent garbage, or said that
    /// the game was over while it was going on) and lost.
    PlayerFailure,
}

/// Everything known about one finished game.
///
/// Serialized as JSON, with the field names as keys, it is one line of the game
/// log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GameRecord {
    /// The name of the player who moved first. A built-in player's name carries
    /// its seed, as in `random:9`.
    pub first: String,
    /// The name of the player who moved second.
    pub second: String,
    /// The search limits every move was asked to respect, such as
    /// `{"move_time_ms":100}`.
    pub limits: SearchLimits,
    /// How many of the first `moves` were given to the players and not chosen by
    /// them.
    pub opening_moves: usize,
    /// The legal moves played, oldest first, as columns `"1"` to `"7"`. An
    /// illegal move that ended the game is not here; see `reason`.
    pub moves: Vec<Column>,
    /// The winning side, `first` or `second`, or `None` (`null`) for a draw.
    pub winner: Option<Side>,
    /// How the game ended: `normal`, `resigned`, `illegal-move` or
    /// `player-failure`.
    pub termination: Termination,
    /// For a game that did not end normally, what happened. Left out otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Plays on from `opening` to the end of the game, checking every move, and
/// returns the record. Both players are told `new_game` first.
///
/// A side loses at once if its player resigns ([`Termination::Resigned`]),
/// plays an illegal move ([`Termination::IllegalMove`]), or fails or says that
/// the game is over while it is going on ([`Termination::PlayerFailure`]).
pub fn play_game<'a>(
    first: &'a mut dyn Player,
    second: &'a mut dyn Player,
    opening: &Game,
    limits: &SearchLimits,
) -> GameRecord {
    let names = [first.name().to_owned(), second.name().to_owned()];
    let mut game = opening.clone();
    let result = play_to_the_end([first, second], &mut game, limits);

    let [first, second] = names;
    let record = GameRecord {
        first,
        second,
        limits: *limits,
        opening_moves: opening.moves().len(),
        moves: game.moves().to_vec(),
        winner: None,
        termination: Termination::Normal,
        reason: None,
    };
    match result {
        Ok(()) => GameRecord {
            winner: match game.outcome() {
                Some(Outcome::Win(side)) => Some(side),
                _ => None,
            },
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

/// Plays `game` until it is over or a side forfeits it.
fn play_to_the_end(
    players: [&mut dyn Player; 2],
    game: &mut Game,
    limits: &SearchLimits,
) -> Result<(), Forfeit> {
    for side in [Side::First, Side::Second] {
        players[side as usize]
            .new_game()
            .map_err(|error| Forfeit::by_error(side, error, "before the game"))?;
    }
    while !game.is_over() {
        let side = game.position().to_move();
        let when = format!("at move {}", game.moves().len() + 1);
        let column = players[side as usize]
            .choose_move(game, limits)
            .map_err(|error| Forfeit::by_error(side, error, &when))?
            .column;
        game.play(column).map_err(|_| Forfeit {
            loser: side,
            termination: Termination::IllegalMove,
            reason: format!("illegal move {column} {when}"),
        })?;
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
            // Wrong, since players are only asked while the game goes on.
            PlayerError::GameOver => (
                Termination::PlayerFailure,
                format!("said {when} that the game is over, but it is not"),
            ),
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

/// Plays `games` games between `a` and `b`, in pairs: both games of a pair start
/// from the same entry of `openings`, with `a` playing the first side in one and
/// `b` in the other. An odd number of games leaves the last pair with one game.
/// Calls `on_game` with each record as it finishes, and returns the tallies for
/// `a` and `b`. `openings` must have an entry for every pair.
///
/// A subprocess player that fails forfeits that game and, since it is dead,
/// every remaining game too: the failures show up as
/// [`Termination::PlayerFailure`] records. A player that resigns loses only
/// that game.
pub(crate) fn run_series<'a>(
    a: &'a mut dyn Player,
    b: &'a mut dyn Player,
    games: u32,
    openings: &[Game],
    limits: &SearchLimits,
    mut on_game: impl FnMut(&GameRecord),
) -> [Tally; 2] {
    let mut tallies = [Tally::new(a.name()), Tally::new(b.name())];
    for game in 0..games {
        let opening = &openings[(game / 2) as usize];
        let (a_side, record) = if game % 2 == 0 {
            (Side::First, play_game(a, b, opening, limits))
        } else {
            (Side::Second, play_game(b, a, opening, limits))
        };
        on_game(&record);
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
