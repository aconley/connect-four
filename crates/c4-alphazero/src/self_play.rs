//! Games that a net plays against itself, to learn from.
//!
//! Every move is chosen by a tree search, which finds better moves than the net suggests on
//! its own. The net then learns to suggest what the search found, and to expect the result
//! that the game had. That makes the next search better still.
//!
//! The games must not all be the same, or the net would only learn about a few positions.
//! Three things vary them:
//!
//! - **Random openings.** Each game starts with a few moves that are picked blindly. How many
//!   is random too, so some games start with the empty board. The net doesn't learn from these
//!   moves, only from the play after them.
//! - **Noise.** Both kinds of search use random numbers at the root, so that they sometimes
//!   look closely at, or play, a move that the net thinks little of.
//! - **Sampled moves**, only with PUCT. The next [`SAMPLED_MOVES`] moves are picked at random,
//!   each with the share of the simulations that it got as its probability. After those, the
//!   most visited move is played, so that the result says something about the positions
//!   before.
//!
//! The last two are from AlphaZero and from Gumbel search. They are not enough here: a net
//! soon becomes sure of the first moves, and in an early trial with Gumbel search, 300 games
//! had only 7 different positions after two moves.
//!
//! Many games are played side by side. Each needs one position judged at a time, so together
//! they give the evaluator a batch, which a net judges much faster than the same positions
//! one by one.

use std::num::NonZeroUsize;

use c4_core::{Column, Outcome, Position, Side};
use rand::seq::{IndexedRandom, IteratorRandom};
use rand::{Rng, RngExt};

use crate::Evaluator;
use crate::tree::Leaf;
use crate::tree_search::{SearchMethod, SearchSettings, TreeSearch, judge};

/// How many moves of a game PUCT picks at random instead of playing the most visited one.
/// That is about a third of a long game, so that the openings differ but most endings are
/// played well. Forced moves don't count.
const SAMPLED_MOVES: usize = 12;

/// The games to play.
#[derive(Clone, Copy, Debug)]
pub struct SelfPlaySettings {
    /// How to search for each move.
    pub search: SearchSettings,
    /// How many games to play.
    pub num_games: usize,
    /// How many random moves a game may start with. Every number from 0 to this is equally
    /// likely.
    pub most_random_moves: u32,
    /// How many games to play side by side, which is also the size of the batches for the
    /// evaluator.
    pub num_parallel_games: NonZeroUsize,
}

/// A position from self-play, and what the net should have said about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelfPlayExample {
    /// The position.
    pub position: Position,
    /// The policy that the search found: a probability for each move, column by column from
    /// the left. 0 for full columns.
    pub policy: [f32; Column::COUNT],
    /// How the game ended for the side to move in `position`.
    pub result: GameResult,
}

/// How a game ended for one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameResult {
    /// The side won.
    Win,
    /// The board filled up.
    Draw,
    /// The other side won.
    Loss,
}

impl GameResult {
    fn new(outcome: Outcome, side: Side) -> Self {
        match outcome {
            Outcome::Win(winner) if winner == side => Self::Win,
            Outcome::Win(_) => Self::Loss,
            Outcome::Draw => Self::Draw,
        }
    }
}

/// Plays games in which `evaluator` guides both sides, and returns every position in which
/// there was more than one legal move. Fails if the evaluator does.
pub fn play_against_itself<E: Evaluator>(
    settings: &SelfPlaySettings,
    evaluator: &mut E,
    rng: &mut impl Rng,
) -> Result<Vec<SelfPlayExample>, E::Error> {
    let mut examples = Vec::new();
    let mut games_to_start = settings.num_games;
    let mut games: Vec<GameInProgress> = Vec::new();
    loop {
        // Every game that is started is also finished. Stopping early instead would leave
        // out mostly long games.
        let new_games = games_to_start.min(settings.num_parallel_games.get() - games.len());
        games
            .extend((0..new_games).map(|_| GameInProgress::new_with_random_opening(settings, rng)));
        games_to_start -= new_games;
        if games.is_empty() {
            return Ok(examples);
        }

        let mut leaves = Vec::with_capacity(games.len());
        games.retain_mut(|game| match game.next_step(rng) {
            NextStep::Judge(leaf) => {
                leaves.push(leaf);
                true
            }
            NextStep::Finished(outcome) => {
                examples.extend(game.examples(outcome));
                false
            }
        });
        if leaves.is_empty() {
            continue;
        }
        let judgments = judge(&leaves, evaluator)?;
        for ((game, leaf), judgment) in games.iter_mut().zip(leaves).zip(&judgments) {
            game.search.expand(leaf, judgment);
        }
    }
}

/// The position after up to `most_moves` random moves. The game is never over in it.
fn random_opening(most_moves: u32, rng: &mut impl Rng) -> Position {
    let mut position = Position::new();
    for _ in 0..rng.random_range(0..=most_moves) {
        let column = position.legal_moves().choose(rng);
        let next = position.after(column.expect("the game is not over"));
        if next.outcome().is_some() {
            break;
        }
        position = next;
    }
    position
}

/// What a game needs to go on.
enum NextStep {
    /// The search needs this position judged.
    Judge(Leaf),
    /// Nothing, because the game is over.
    Finished(Outcome),
}

/// A position in which a search chose a move, and the policy that it found.
struct SearchedPosition {
    position: Position,
    policy: [f32; Column::COUNT],
}

struct GameInProgress {
    settings: SearchSettings,
    position: Position,
    /// The search for the move in `position`, unless the game is over.
    search: TreeSearch,
    /// The positions so far in which there was a choice.
    searched: Vec<SearchedPosition>,
}

impl GameInProgress {
    /// Starts a game after up to `most_random_moves` random moves.
    fn new_with_random_opening(settings: &SelfPlaySettings, rng: &mut impl Rng) -> Self {
        let position = random_opening(settings.most_random_moves, rng);
        Self {
            settings: settings.search,
            position,
            search: TreeSearch::exploring(position, &settings.search, rng),
            searched: Vec::new(),
        }
    }

    /// Plays on until a position has to be judged or the game is over.
    fn next_step(&mut self, rng: &mut impl Rng) -> NextStep {
        loop {
            if let Some(outcome) = self.position.outcome() {
                return NextStep::Finished(outcome);
            }
            let mut moves = self.position.legal_moves();
            let column = match (moves.next(), moves.next()) {
                // A search would find nothing out about a forced move.
                (Some(only_move), None) => only_move,
                _ => match self.search.next_leaf() {
                    Some(leaf) => return NextStep::Judge(leaf),
                    None => self.choose_move(rng),
                },
            };
            self.position = self.position.after(column);
            if !self.position.is_over() {
                self.search = TreeSearch::exploring(self.position, &self.settings, rng);
            }
        }
    }

    /// Picks a move by what the finished search found.
    fn choose_move(&mut self, rng: &mut impl Rng) -> Column {
        let result = self.search.result();
        let sampled =
            self.settings.method == SearchMethod::Puct && self.searched.len() < SAMPLED_MOVES;
        self.searched.push(SearchedPosition {
            position: self.position,
            policy: result.policy,
        });
        if sampled {
            let columns: Vec<Column> = self.position.legal_moves().collect();
            *columns
                .choose_weighted(rng, |column| result.policy[column.index()])
                .expect("the shares of the legal moves add up to 1")
        } else {
            result.column
        }
    }

    /// What there is to learn from the game, which ended with `outcome`.
    fn examples(&self, outcome: Outcome) -> impl Iterator<Item = SelfPlayExample> {
        self.searched.iter().map(move |searched| SelfPlayExample {
            position: searched.position,
            policy: searched.policy,
            result: GameResult::new(outcome, searched.position.to_move()),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::num::NonZeroU32;

    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;
    use crate::Judgment;
    use crate::evaluator::test_evaluators::{JudgeWith, no_idea};

    const METHODS: [SearchMethod; 2] = [SearchMethod::Puct, SearchMethod::Gumbel];

    /// Plays `num_games` games, up to 4 at a time.
    fn play(
        method: SearchMethod,
        num_games: usize,
        judge: impl FnMut(&Position) -> Judgment,
    ) -> Vec<SelfPlayExample> {
        let settings = SelfPlaySettings {
            search: SearchSettings {
                method,
                simulations: NonZeroU32::new(10).unwrap(),
            },
            num_games,
            most_random_moves: 0,
            num_parallel_games: NonZeroUsize::new(4).unwrap(),
        };
        let mut rng = StdRng::seed_from_u64(1);
        let Ok(examples) = play_against_itself(&settings, &mut JudgeWith(judge), &mut rng);
        examples
    }

    /// The examples of each game, in the order in which the games ended.
    fn by_game(examples: &[SelfPlayExample]) -> Vec<&[SelfPlayExample]> {
        examples
            .chunk_by(|_, next| next.position != Position::new())
            .collect()
    }

    #[test]
    fn every_game_is_played_to_its_end() {
        for method in METHODS {
            for num_games in [0, 1, 10] {
                let examples = play(method, num_games, no_idea);
                let played = by_game(&examples);
                assert_eq!(played.len(), num_games, "{method:?}");
                for game in played {
                    // Each side has at least 4 pieces when it has won.
                    assert!(game.len() >= 7, "{method:?}: {}", game.len());
                }
            }
        }
    }

    #[test]
    fn the_result_is_that_of_the_side_to_move() {
        for method in METHODS {
            let examples = play(method, /*num_games=*/ 10, no_idea);
            for game in by_game(&examples) {
                let winner = game.last().unwrap();
                // Unless the board fills up, the side that moved last has won. A position with
                // one legal move is not in the examples, but most games end before that.
                for example in game {
                    let same_side = example.position.to_move() == winner.position.to_move();
                    let expected = match winner.result {
                        GameResult::Draw => GameResult::Draw,
                        result if same_side => result,
                        GameResult::Win => GameResult::Loss,
                        GameResult::Loss => GameResult::Win,
                    };
                    assert_eq!(example.result, expected, "{method:?}");
                }
            }
            let won_by_last_searched_move = |game: &&[SelfPlayExample]| {
                let last = game.last().unwrap();
                let wins = |column| last.position.after(column).outcome().is_some();
                last.position.legal_moves().any(wins) && last.result == GameResult::Win
            };
            let games = by_game(&examples);
            assert!(
                games
                    .iter()
                    .filter(|game| won_by_last_searched_move(game))
                    .count()
                    >= 8
            );
        }
    }

    #[test]
    fn games_differ_even_if_the_net_always_judges_the_same() {
        for method in METHODS {
            let examples = play(method, /*num_games=*/ 10, no_idea);
            let openings: HashSet<u64> = by_game(&examples)
                .iter()
                .map(|game| game[4].position.key())
                .collect();
            assert!(openings.len() >= 8, "{method:?}: {openings:?}");
        }
    }

    #[test]
    fn games_start_after_any_number_of_random_moves_up_to_the_most() {
        let mut rng = StdRng::seed_from_u64(1);
        let openings: Vec<Position> = (0..500).map(|_| random_opening(5, &mut rng)).collect();
        let pieces: HashSet<usize> = openings.iter().map(Position::piece_count).collect();
        assert_eq!(pieces, (0..=5).collect());
        let of_two: HashSet<u64> = openings
            .iter()
            .filter(|opening| opening.piece_count() == 2)
            .map(Position::key)
            .collect();
        assert!(of_two.len() > 25, "{} of 49", of_two.len());
    }

    #[test]
    fn a_random_opening_never_ends_the_game() {
        let mut rng = StdRng::seed_from_u64(1);
        for _ in 0..200 {
            assert_eq!(random_opening(42, &mut rng).outcome(), None);
        }
    }

    #[test]
    fn the_same_seed_gives_the_same_games() {
        for method in METHODS {
            assert_eq!(
                play(method, /*num_games=*/ 5, no_idea),
                play(method, /*num_games=*/ 5, no_idea)
            );
        }
    }

    #[test]
    fn a_sure_net_is_followed_most_of_the_time_but_not_always() {
        // It is sure of the leftmost legal move, so every column fills up in turn.
        for method in METHODS {
            let examples = play(method, /*num_games=*/ 40, |position| {
                let mut judgment = no_idea(position);
                let first = position.legal_moves().next().unwrap();
                judgment.policy_logits[first.index()] = 3.0;
                judgment
            });
            // e^3 against six times 1 is a probability of 77%.
            let second_positions: Vec<Position> = by_game(&examples)
                .iter()
                .map(|game| game[1].position)
                .collect();
            let favorite = Position::new().after(Column::all().next().unwrap());
            let followed = second_positions.iter().filter(|&&p| p == favorite).count();
            assert!((20..40).contains(&followed), "{method:?}: {followed}");
        }
    }
}
