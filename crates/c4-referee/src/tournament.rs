//! Tournaments in which every player meets every other.

use c4_core::{Rules, Side};
use c4_oracle::Solution;
use c4_players::{Player, SearchLimits};

use crate::grade::grade_game;
use crate::rating::{PairResult, elo_ratings};
use crate::{GameRecord, Grade, Tally, run_series};

/// How one player did in a tournament.
#[derive(Clone, Debug)]
pub struct Standing {
    /// The player's name and its results over all of its games.
    pub tally: Tally,
    /// The player's Elo rating. Only differences between players of the same
    /// tournament mean anything; the average is 0.
    pub elo: f64,
    /// How close the player's moves came to perfect play.
    pub grade: Grade,
}

impl Standing {
    /// The standing of a player that has not played yet.
    fn new(name: &str) -> Self {
        Self {
            tally: Tally::new(name),
            elo: 0.0,
            grade: Grade::default(),
        }
    }
}

/// Plays `games_per_pair` games between every two of `players`, who take turns
/// moving first, and returns the standings in the order of `players`. Calls
/// `on_game` with each record as it finishes.
///
/// The variant is solved first, to grade the moves, which takes about ten seconds
/// for Connect 4. A player that fails or resigns loses the game, and the
/// moves it made until then are still graded.
///
/// The seeds of the players alone decide the games, as in [`run_series`]. Two
/// players that always choose the same moves repeat the same two games, so their
/// results say less than the number of games suggests.
pub fn run_tournament(
    players: &mut [Box<dyn Player>],
    games_per_pair: u32,
    rules: Rules,
    limits: &SearchLimits,
    mut on_game: impl FnMut(&GameRecord),
) -> Vec<Standing> {
    let solution = Solution::shared(rules.topology);
    let mut standings: Vec<Standing> = players
        .iter()
        .map(|player| Standing::new(player.name()))
        .collect();
    let mut results = Vec::new();
    for b in 1..players.len() {
        // Split the players so that both of a pair can be borrowed at once.
        let (before, rest) = players.split_at_mut(b);
        for (a, player_a) in before.iter_mut().enumerate() {
            let [tally_a, tally_b] = run_series(
                player_a.as_mut(),
                rest[0].as_mut(),
                games_per_pair,
                rules,
                limits,
                |record, a_side| {
                    let grades = grade_game(record, solution);
                    let (grade_a, grade_b) = match a_side {
                        Side::First => (grades.first, grades.second),
                        Side::Second => (grades.second, grades.first),
                    };
                    standings[a].grade.add(&grade_a);
                    standings[b].grade.add(&grade_b);
                    on_game(record);
                },
            );
            results.push(PairResult {
                a,
                b,
                score_a: f64::from(tally_a.wins) + f64::from(tally_a.draws) / 2.0,
                games: games_per_pair,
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
