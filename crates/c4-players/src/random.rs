use c4_core::{Bitboard, Move, Square};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

use crate::{Game, Player, PlayerError, SearchLimits};

/// Plays a uniformly random legal placement, passing only when it has to.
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

/// A uniformly random square of `squares`, which must not be empty.
pub(crate) fn pick_square(squares: Bitboard, rng: &mut impl rand::Rng) -> Square {
    let pick = rng.random_range(0..squares.count());
    squares.iter().nth(pick).expect("pick is below the count")
}

impl Player for RandomPlayer {
    fn name(&self) -> &str {
        "random"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError> {
        let position = game.position();
        if position.is_over() {
            return Ok(None);
        }
        let placements = position.legal_placements();
        let mv = if placements.is_empty() {
            Move::Pass
        } else {
            Move::Place(pick_square(placements, &mut self.rng))
        };
        Ok(Some(mv))
    }
}
