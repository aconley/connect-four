use c4_core::{Column, Outcome, Position};
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::IteratorRandom;

use crate::{Game, Player, PlayerError, SearchLimits};

/// Takes a win if there is one. Otherwise avoids the moves that let the
/// opponent win at once, and among the rest plays as near the center column as
/// it can. Ties are broken at random.
#[derive(Debug)]
pub struct GreedyPlayer {
    rng: StdRng,
}

impl GreedyPlayer {
    /// Creates a player whose tie-breaking is determined by `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            rng: StdRng::seed_from_u64(seed),
        }
    }
}

/// A move with which the side to move in `position` wins at once, if there is one.
fn winning_move(position: &Position) -> Option<Column> {
    let win = Some(Outcome::Win(position.to_move()));
    position
        .legal_moves()
        .find(|&column| position.after(column).outcome() == win)
}

impl Player for GreedyPlayer {
    fn name(&self) -> &str {
        "greedy"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<Option<Column>, PlayerError> {
        let position = game.position();
        if let Some(column) = winning_move(position) {
            return Ok(Some(column));
        }
        let mut candidates: Vec<Column> = position
            .legal_moves()
            .filter(|&column| winning_move(&position.after(column)).is_none())
            .collect();
        // Every move loses, but one of them has to be played.
        if candidates.is_empty() {
            candidates = position.legal_moves().collect();
        }
        let from_center = |column: &Column| column.index().abs_diff(Column::COUNT / 2);
        let Some(nearest) = candidates.iter().map(from_center).min() else {
            return Ok(None);
        };
        Ok(candidates
            .into_iter()
            .filter(|column| from_center(column) == nearest)
            .choose(&mut self.rng))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The names of the moves that greedy chooses with various seeds in the game
    /// after `moves`, one digit each.
    fn choices(moves: &str) -> String {
        let moves = moves.chars().map(|m| m.to_string().parse().unwrap());
        let game = Game::from_moves(moves).unwrap();
        let chosen: BTreeSet<String> = (0..40)
            .filter_map(|seed| {
                GreedyPlayer::new(seed)
                    .choose_move(&game, &SearchLimits::default())
                    .expect("greedy never fails")
                    .map(|column| column.to_string())
            })
            .collect();
        chosen.into_iter().collect()
    }

    #[test]
    fn greedy_opens_in_the_center() {
        assert_eq!(choices(""), "4");
    }

    #[test]
    fn greedy_takes_a_win() {
        // X has three in column 1.
        assert_eq!(choices("121516"), "1");
    }

    #[test]
    fn greedy_prefers_winning_to_blocking() {
        // O has three in column 7 and X in column 1, with X to move.
        assert_eq!(choices("171717"), "1");
    }

    #[test]
    fn greedy_blocks_a_win() {
        // X has three in column 1, with O to move.
        assert_eq!(choices("12121"), "1");
    }

    #[test]
    fn greedy_does_not_play_below_a_winning_cell_of_the_opponent() {
        // X has three in the second row, in columns 1 to 3, and column 4 is
        // empty, so a piece of O there would let X complete the line.
        let chosen = choices("3112273");
        assert!(!chosen.is_empty() && !chosen.contains('4'), "{chosen}");
    }

    #[test]
    fn different_seeds_break_ties_differently() {
        // Column 4 is full, so 3 and 5 are equally near the center.
        assert_eq!(choices("444444"), "35");
    }

    #[test]
    fn greedy_still_moves_when_every_move_loses() {
        // X has columns 3 to 5 of the bottom row, open at both ends.
        assert_eq!(choices("33445"), "4");
    }

    #[test]
    fn greedy_returns_none_when_the_game_is_over() {
        assert_eq!(choices("1212121"), "");
    }
}
