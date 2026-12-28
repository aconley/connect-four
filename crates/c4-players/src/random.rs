use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use crate::{ChosenMove, Game, Player, PlayerError, SearchLimits};

/// Plays a uniformly random legal move.
#[derive(Debug)]
pub struct RandomPlayer {
    rng: StdRng,
}

impl RandomPlayer {
    /// Creates a player whose choices are determined by `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
        }
    }
}

impl Player for RandomPlayer {
    fn name(&self) -> &str {
        "random"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        let legal = game.position().legal_moves();
        let column = legal.choose(&mut self.rng).ok_or(PlayerError::GameOver)?;
        Ok(ChosenMove::without_evaluation(column))
    }
}
