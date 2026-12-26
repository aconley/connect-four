use c4_core::{Bitboard, Move};
use rand::SeedableRng;
use rand::rngs::StdRng;

use crate::random::pick_square;
use crate::{Game, Player, PlayerError, SearchLimits};

/// Looks one move ahead and plays the placement that leaves the opponent the
/// fewest legal placements.
///
/// Placing a piece removes the same one square from the mover's own options
/// whichever square is chosen, so "my options minus the opponent's" reduces
/// to the opponent's options alone. Ties are broken at random.
/// Passes only when it has to.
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

impl Player for GreedyPlayer {
    fn name(&self) -> &str {
        "greedy"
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
        let mut best = Bitboard::EMPTY;
        let mut fewest = usize::MAX;
        for square in position.legal_placements().iter() {
            let after = position.after(Move::Place(square));
            let replies = after.legal_placements().count();
            if replies < fewest {
                fewest = replies;
                best = Bitboard::EMPTY;
            }
            if replies == fewest {
                best.insert(square);
            }
        }
        let mv = if best.is_empty() {
            Move::Pass
        } else {
            Move::Place(pick_square(best, &mut self.rng))
        };
        Ok(Some(mv))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use c4_core::{Position, Rules, Square};
    use proptest::prelude::*;

    use super::*;
    use crate::RandomPlayer;

    const VARIANTS: [Rules; 2] = [Rules::BRITISH_SQUARES, Rules::BRITISH_DONUTS];

    fn place(name: &str) -> Move {
        Move::Place(name.parse().unwrap())
    }

    fn choose(player: &mut GreedyPlayer, game: &Game) -> Option<Move> {
        player
            .choose_move(game, &SearchLimits::default())
            .expect("greedy never fails")
    }

    /// The number of placements the opponent has after the mover places on
    /// `square`.
    fn replies_after(position: &Position, square: Square) -> usize {
        let mut after = *position;
        after.play(Move::Place(square)).unwrap();
        after.legal_placements().count()
    }

    /// A game after up to `plies` random moves (fewer if it ends first).
    fn random_game(rules: Rules, seed: u64, plies: usize) -> Game {
        let mut random = RandomPlayer::new(seed);
        let mut game = Game::new(rules);
        for _ in 0..plies {
            match random.choose_move(&game, &SearchLimits::default()) {
                Ok(Some(mv)) => game.play(mv).unwrap(),
                _ => break,
            }
        }
        game
    }

    #[test]
    fn greedy_opens_in_the_interior_where_a_piece_blocks_four_squares() {
        // Corners and edges block only two or three squares for the opponent.
        let interior = ["b2", "c2", "d2", "b3", "d3", "b4", "c4", "d4"].map(place);
        let game = Game::new(Rules::BRITISH_SQUARES);
        for seed in 0..20 {
            let mv = choose(&mut GreedyPlayer::new(seed), &game).unwrap();
            assert!(interior.contains(&mv), "seed {seed}: {mv:?}");
        }
    }

    #[test]
    fn different_seeds_break_ties_differently() {
        // The opening has eight tied interior squares.
        let game = Game::new(Rules::BRITISH_SQUARES);
        let chosen: HashSet<Move> = (0..20)
            .map(|seed| choose(&mut GreedyPlayer::new(seed), &game).unwrap())
            .collect();
        assert!(chosen.len() > 1, "every seed chose {chosen:?}");
    }

    #[test]
    fn the_same_seed_plays_the_same_whole_game() {
        for rules in VARIANTS {
            let play = |seed| {
                let mut greedy = GreedyPlayer::new(seed);
                let mut game = Game::new(rules);
                while let Some(mv) = choose(&mut greedy, &game) {
                    game.play(mv).unwrap();
                }
                game.moves().to_vec()
            };
            for seed in 0..10 {
                assert_eq!(play(seed), play(seed), "{rules:?}, seed {seed}");
            }
        }
    }

    #[test]
    fn greedy_passes_when_no_placement_is_legal() {
        // Random games reach a forced pass quickly; take the first one.
        let game = (0..1000)
            .flat_map(|seed| (1..50).map(move |plies| (seed, plies)))
            .map(|(seed, plies)| random_game(Rules::BRITISH_SQUARES, seed, plies))
            .find(|game| !game.is_over() && game.position().legal_placements().is_empty())
            .expect("some random game reaches a forced pass");
        assert_eq!(choose(&mut GreedyPlayer::new(0), &game), Some(Move::Pass));
    }

    #[test]
    fn greedy_returns_none_when_the_game_is_over() {
        for rules in VARIANTS {
            let game = random_game(rules, 7, usize::MAX);
            assert!(game.is_over());
            assert_eq!(choose(&mut GreedyPlayer::new(0), &game), None);
        }
    }

    proptest! {
        #[test]
        fn greedy_always_leaves_the_opponent_the_fewest_placements(
            seed in any::<u64>(),
            plies in 0..50usize,
            torus in any::<bool>(),
        ) {
            let game = random_game(VARIANTS[usize::from(torus)], seed, plies);
            let position = game.position();
            let placements = position.legal_placements();
            match choose(&mut GreedyPlayer::new(seed), &game) {
                None => prop_assert!(game.is_over()),
                Some(Move::Pass) => prop_assert!(placements.is_empty()),
                Some(Move::Place(chosen)) => {
                    prop_assert!(placements.contains(chosen));
                    let fewest = placements
                        .iter()
                        .map(|square| replies_after(position, square))
                        .min()
                        .unwrap();
                    prop_assert_eq!(replies_after(position, chosen), fewest);
                }
            }
        }
    }
}
