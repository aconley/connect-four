//! Elo ratings from the results of a tournament.
//!
//! Elo's model says how a difference in rating turns into results: a player
//! rated `d` points above its opponent scores `1 / (1 + 10^(-d / 400))` per game
//! on average, where a win scores 1 and a draw 1/2. So equal players score 0.5
//! each, and a player 200 points ahead scores about 0.76.
//!
//! We look for the ratings under which every player's expected total score
//! equals the score it really got. For two players who played 100 games that
//! ended 76 to 24, those are ratings 200 points apart. (To keep every rating
//! finite, [`elo_ratings`] first adds a draw to the results of each pair, which
//! makes it 198.) With more players,
//! changing one rating changes what the others are expected to score, so we
//! approach the answer in steps.
//!
//! Write each player's strength as `s = 10^(rating / 400)`. Then the model says
//! that a player scores `s / (s + t)` per game against an opponent of strength
//! `t`, and the condition above becomes
//!
//! ```text
//! score = sum over opponents of games * s / (s + t)
//! ```
//!
//! Each step solves this for the `s` in front of the fraction, using the previous
//! strengths inside the sum. This is the standard method for this model (called
//! Bradley-Terry in statistics), and it always converges.

/// The games between two players of a tournament, who are named by their
/// index.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PairResult {
    pub a: usize,
    pub b: usize,
    /// What `a` scored: 1 for each win and 1/2 for each draw.
    pub score_a: f64,
    /// How many games they played.
    pub games: u32,
}

/// The Elo ratings of `players` players, shifted so that their average is 0.
/// `results` must hold every pair of players once.
///
/// A player that wins every game would have an infinite rating, because any
/// finite one expects it to lose sometimes. To prevent that, every pair counts as
/// having played one more game, a draw. This pulls ratings together a little, and
/// less so the more games there are.
pub(crate) fn elo_ratings(players: usize, results: &[PairResult]) -> Vec<f64> {
    // Stop when a step changes no rating by more than this, in Elo points. It has
    // to be tiny: when some players win almost every game, each step covers less
    // than a thousandth of the distance that is left.
    const SMALLEST_STEP: f64 = 1e-6;
    // Only makes sure that the loop ends. A tournament of ten players and a
    // thousand games for each pair stays well below it.
    const MAX_STEPS: usize = 1_000_000;

    let mut scores = vec![0.0; players];
    for result in results {
        let score_b = f64::from(result.games) - result.score_a;
        scores[result.a] += result.score_a + 0.5;
        scores[result.b] += score_b + 0.5;
    }
    let mut ratings = vec![0.0; players];
    for _ in 0..MAX_STEPS {
        let next = next_ratings(&ratings, &scores, results);
        let change = ratings
            .iter()
            .zip(&next)
            .map(|(old, new)| (old - new).abs())
            .fold(0.0, f64::max);
        ratings = next;
        if change < SMALLEST_STEP {
            break;
        }
    }
    ratings
}

/// Takes one step from `ratings` towards those that explain `scores`, as the module
/// documentation describes. Both count the extra draw of each pair.
fn next_ratings(ratings: &[f64], scores: &[f64], results: &[PairResult]) -> Vec<f64> {
    let strengths: Vec<f64> = ratings
        .iter()
        .map(|rating| 10_f64.powf(rating / 400.0))
        .collect();
    // For each player, the sum over opponents of `games / (s + t)`.
    let mut sums = vec![0.0; ratings.len()];
    for result in results {
        let games = f64::from(result.games + 1);
        let term = games / (strengths[result.a] + strengths[result.b]);
        sums[result.a] += term;
        sums[result.b] += term;
    }
    let mut next: Vec<f64> = scores
        .iter()
        .zip(&sums)
        .map(|(score, sum)| 400.0 * (score / sum).log10())
        .collect();
    // Only differences between ratings matter, so the average is free.
    let average = next.iter().sum::<f64>() / ratings.len() as f64;
    next.iter_mut().for_each(|rating| *rating -= average);
    next
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn pair(a: usize, b: usize, score_a: f64, games: u32) -> PairResult {
        PairResult {
            a,
            b,
            score_a,
            games,
        }
    }

    /// What Elo's model expects a player to score per game.
    fn expected_score(rating: f64, opponent: f64) -> f64 {
        1.0 / (1.0 + 10_f64.powf((opponent - rating) / 400.0))
    }

    #[test]
    fn two_players_are_apart_by_the_elo_formula() {
        // With the added draw, about 760 out of 1000 is just what the model expects
        // from a lead of 200 points.
        let score = 1001.0 * expected_score(200.0, 0.0) - 0.5;
        let ratings = elo_ratings(2, &[pair(0, 1, score, 1000)]);
        assert!((ratings[0] - 100.0).abs() < 0.1, "{ratings:?}");
        assert!((ratings[1] + 100.0).abs() < 0.1, "{ratings:?}");
    }

    #[test]
    fn equal_results_give_equal_ratings() {
        let results = [
            pair(0, 1, 5.0, 10),
            pair(0, 2, 5.0, 10),
            pair(1, 2, 5.0, 10),
        ];
        for rating in elo_ratings(3, &results) {
            assert!(rating.abs() < 0.01);
        }
    }

    #[test]
    fn ratings_are_right_even_when_every_result_is_lopsided() {
        // Each player wins every game against all players after it.
        const PLAYERS: usize = 6;
        const GAMES: u32 = 1000;
        let mut results = Vec::new();
        for b in 1..PLAYERS {
            for a in 0..b {
                results.push(pair(a, b, f64::from(GAMES), GAMES));
            }
        }
        let ratings = elo_ratings(PLAYERS, &results);
        for player in 0..PLAYERS {
            let games = f64::from(GAMES + 1);
            let expected: f64 = (0..PLAYERS)
                .filter(|&other| other != player)
                .map(|other| games * expected_score(ratings[player], ratings[other]))
                .sum();
            let beaten = (PLAYERS - 1 - player) as f64;
            let scored = f64::from(GAMES) * beaten + 0.5 * (PLAYERS - 1) as f64;
            assert!((scored - expected).abs() < 0.001, "{scored} {expected}");
        }
    }

    #[test]
    fn a_player_that_wins_every_game_gets_a_finite_rating() {
        let ratings = elo_ratings(2, &[pair(0, 1, 10.0, 10)]);
        assert!(ratings[0].is_finite() && ratings[0] > ratings[1] + 400.0);
    }

    proptest! {
        #[test]
        fn every_player_is_expected_to_score_what_it_scored(
            half_points in prop::array::uniform6(0_u32..=80),
        ) {
            const GAMES: u32 = 40;
            let pairs = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
            let results: Vec<_> = pairs
                .iter()
                .zip(half_points)
                .map(|(&(a, b), half)| pair(a, b, f64::from(half) / 2.0, GAMES))
                .collect();
            let ratings = elo_ratings(4, &results);
            prop_assert!(ratings.iter().sum::<f64>().abs() < 0.01);
            for player in 0..4 {
                let mut scored = 0.0;
                let mut expected = 0.0;
                for r in &results {
                    let (score, opponent) = if r.a == player {
                        (r.score_a, r.b)
                    } else if r.b == player {
                        (f64::from(GAMES) - r.score_a, r.a)
                    } else {
                        continue;
                    };
                    // The extra game is a draw.
                    scored += score + 0.5;
                    expected += f64::from(GAMES + 1)
                        * expected_score(ratings[player], ratings[opponent]);
                }
                prop_assert!((scored - expected).abs() < 0.01, "{} {}", scored, expected);
            }
        }
    }
}
