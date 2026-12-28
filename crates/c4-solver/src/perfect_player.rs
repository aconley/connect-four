//! A player that never gives anything away.
//!
//! It runs an alpha-beta search, as `hard` does, but without a time limit: the search
//! always goes on to the end of the game, so it never has to estimate a position. The
//! [`Solver`] does that for the position after each legal move, and looks the first
//! moves of a game up in the openings. How the search works is explained in the module
//! [`solver`](crate::solver).

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use c4_core::{Column, Outcome, Position};
use c4_players::{Game, Player, PlayerError, SearchLimits};
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use crate::Solver;
use crate::solver::Cancelled;

/// Plays a move with the best exact [`Score`](crate::Score): it wins as soon as it can,
/// and otherwise holds out as long as it can. Ties are broken at random.
///
/// It uses [`Solver::shared`] and takes as long as that needs, whatever the limits say.
/// That is at most about 10 seconds just after the openings, and soon almost nothing.
#[derive(Debug)]
pub struct PerfectPlayer {
    rng: StdRng,
    /// See [`Player::stop_when`].
    stop: Arc<AtomicBool>,
}

impl PerfectPlayer {
    /// Creates a player whose tie-breaking is determined by `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
            stop: Arc::default(),
        }
    }
}

/// The moves that need no search to be seen as the best: those that win at once, or
/// the only legal one.
fn obvious_moves(position: &Position) -> Vec<Column> {
    let win = Some(Outcome::Win(position.to_move()));
    let legal: Vec<Column> = position.legal_moves().collect();
    let winning: Vec<Column> = legal
        .iter()
        .copied()
        .filter(|&column| position.after(column).outcome() == win)
        .collect();
    if !winning.is_empty() {
        winning
    } else if legal.len() == 1 {
        legal
    } else {
        Vec::new()
    }
}

impl Player for PerfectPlayer {
    fn name(&self) -> &str {
        "perfect"
    }

    fn stop_when(&mut self, stop: Arc<AtomicBool>) {
        self.stop = stop;
    }

    fn choose_move(&mut self, game: &Game, _limits: &SearchLimits) -> Result<Column, PlayerError> {
        let position = game.position();
        if position.is_over() {
            return Err(PlayerError::GameOver);
        }
        let mut best = obvious_moves(position);
        if best.is_empty() {
            let scores = Solver::shared()
                .scores_unless(&self.stop, position)
                .map_err(|Cancelled| PlayerError::Failed("stopped".to_owned()))?;
            let highest = scores.iter().flatten().max();
            best = Column::all()
                .filter(|column| scores[column.index()].as_ref() == highest)
                .collect();
        }
        let column = best.into_iter().choose(&mut self.rng);
        Ok(column.expect("an unfinished position has a best move"))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The names of the moves that are chosen with various seeds after `moves`, one
    /// digit each.
    fn choices(moves: &str) -> String {
        let moves = moves.chars().map(|m| m.to_string().parse().unwrap());
        let game = Game::from_moves(moves).unwrap();
        let chosen: BTreeSet<String> = (0..20)
            .map(|seed| {
                PerfectPlayer::new(seed)
                    .choose_move(&game, &SearchLimits::default())
                    .unwrap()
                    .to_string()
            })
            .collect();
        chosen.into_iter().collect()
    }

    #[test]
    fn perfect_takes_a_win() {
        // Early, so this only works without a search.
        assert_eq!(choices("121212"), "1");
    }

    #[test]
    fn perfect_plays_the_move_with_the_best_score() {
        // X wins at the 23rd piece in column 1 alone.
        assert_eq!(choices("6477353636445377121212"), "1");
    }

    #[test]
    fn perfect_has_no_move_when_the_game_is_over() {
        let moves = "1212121".chars().map(|m| m.to_string().parse().unwrap());
        let game = Game::from_moves(moves).unwrap();
        let column = PerfectPlayer::new(0).choose_move(&game, &SearchLimits::default());
        assert_eq!(column, Err(PlayerError::GameOver));
    }
}
