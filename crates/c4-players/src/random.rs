use rand::rngs::StdRng;
use rand::seq::IteratorRandom;
use rand::{Rng, SeedableRng};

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

/// A game of `num_moves` uniformly random legal moves, or `None` if it ended before.
pub fn random_game(num_moves: usize, rng: &mut impl Rng) -> Option<Game> {
    let mut game = Game::new();
    for _ in 0..num_moves {
        let column = game.position().legal_moves().choose(rng)?;
        game.play(column).expect("the move is legal");
    }
    Some(game)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_random_game_has_the_number_of_moves() {
        let mut rng = StdRng::seed_from_u64(0);
        for num_moves in 0..=6 {
            let game = random_game(num_moves, &mut rng).unwrap();
            assert_eq!(game.moves().len(), num_moves);
        }
    }

    #[test]
    fn there_is_no_random_game_longer_than_the_board() {
        let mut rng = StdRng::seed_from_u64(0);
        assert_eq!(random_game(43, &mut rng), None);
    }
}
