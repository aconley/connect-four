//! Tournaments in which every player meets every other.

use c4_players::{Game, Player, RandomPlayer, SearchLimits};

use crate::rating::{PairResult, elo_ratings};
use crate::runner::run_series;
use crate::{GameRecord, Tally};

/// The most random moves that a game can open with. The seventh move is the first
/// that can win, so no opening of this length has ended the game.
pub const MAX_OPENING_MOVES: usize = 6;

/// How a tournament is played.
#[derive(Clone, Copy, Debug)]
pub struct TournamentSettings {
    /// How many games every two players play against each other. They come in
    /// pairs that share an opening, with the players swapping sides.
    pub games_per_pairing: u32,
    /// How many random moves each game opens with, at most
    /// [`MAX_OPENING_MOVES`].
    pub opening_moves: usize,
    /// Seed for the random openings.
    pub seed: u64,
    /// The search limits for every move.
    pub limits: SearchLimits,
}

/// How one player did in a tournament.
#[derive(Clone, Debug)]
pub struct Standing {
    /// The player's name and its results over all of its games.
    pub tally: Tally,
    /// The player's Elo rating. Only differences between players of the same
    /// tournament mean anything; the average is 0.
    pub elo: f64,
}

/// Plays `games_per_pairing` games between every two of `players`, and returns
/// the standings in the order of `players`. Calls `on_game` with each record as
/// it finishes. Every two players meet on the same series of openings.
///
/// A player that fails or resigns loses the game.
///
/// The seeds of the players and of the openings alone decide the games. Two
/// players that always choose the same moves repeat themselves when an opening
/// repeats, so their results say less than the number of games suggests.
///
/// # Panics
///
/// If `opening_moves` is more than [`MAX_OPENING_MOVES`].
pub fn run_tournament(
    players: &mut [Box<dyn Player>],
    settings: &TournamentSettings,
    mut on_game: impl FnMut(&GameRecord),
) -> Vec<Standing> {
    let games = settings.games_per_pairing;
    let openings = random_openings(games.div_ceil(2), settings.opening_moves, settings.seed);
    let mut standings: Vec<Standing> = players
        .iter()
        .map(|player| Standing {
            tally: Tally::new(player.name()),
            elo: 0.0,
        })
        .collect();
    let mut results = Vec::new();
    for b in 1..players.len() {
        // Split the players so that both of a pair can be borrowed at once.
        let (before, rest) = players.split_at_mut(b);
        for (a, player_a) in before.iter_mut().enumerate() {
            let [tally_a, tally_b] = run_series(
                player_a.as_mut(),
                rest[0].as_mut(),
                games,
                &openings,
                &settings.limits,
                &mut on_game,
            );
            results.push(PairResult {
                a,
                b,
                score_a: f64::from(tally_a.wins) + f64::from(tally_a.draws) / 2.0,
                games,
            });
            standings[a].tally.add(&tally_a);
            standings[b].tally.add(&tally_b);
        }
    }
    let ratings = elo_ratings(standings.len(), &results);
    for (standing, elo) in standings.iter_mut().zip(ratings) {
        standing.elo = elo;
    }
    standings
}

/// `count` games of `moves` uniformly random legal moves each.
fn random_openings(count: u32, moves: usize, seed: u64) -> Vec<Game> {
    assert!(moves <= MAX_OPENING_MOVES, "too many opening moves");
    // The openings need random numbers of their own: from the plain seed, a player
    // `random` with the same seed would repeat the moves of the opening. The
    // constant is arbitrary.
    const OPENINGS_STREAM: u64 = 0x6f70_656e_696e_6773;
    let mut random = RandomPlayer::new(seed ^ OPENINGS_STREAM);
    (0..count)
        .map(|_| {
            let mut game = Game::new();
            for _ in 0..moves {
                let column = random
                    .choose_move(&game, &SearchLimits::default())
                    .ok()
                    .flatten()
                    .expect("a game this short is not over");
                game.play(column).expect("random moves are legal");
            }
            game
        })
        .collect()
}
