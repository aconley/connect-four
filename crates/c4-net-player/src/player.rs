//! The player that searches with a neural net.

use std::error::Error;
use std::num::NonZeroU32;

use c4_alphazero::{Evaluator, SearchMethod, SearchSettings, search_position};
use c4_players::{ChosenMove, Evaluation, Game, Percent, Player, PlayerError, SearchLimits};

/// Plays the way AlphaZero does: a tree search, guided by an [`Evaluator`] such as
/// [`NetEvaluator`](crate::NetEvaluator).
///
/// The search looks at a number of positions, or at fewer if the time is up before, which it
/// checks between two positions. A limit on the depth has no effect, because the search looks
/// much further ahead after some moves than after others.
///
/// It makes no random choices: without a time limit, it always plays the same move in the same
/// position. With its move it says what score it expects, but it is never certain of a result.
pub struct AlphaZeroPlayer<E> {
    evaluator: E,
    simulations: NonZeroU32,
}

impl<E: Evaluator> AlphaZeroPlayer<E> {
    /// Creates a player that looks at up to `simulations` positions for each move, after the
    /// one that it moves in.
    pub fn new(evaluator: E, simulations: NonZeroU32) -> Self {
        Self {
            evaluator,
            simulations,
        }
    }
}

impl<E: Evaluator<Error: Error>> Player for AlphaZeroPlayer<E> {
    fn name(&self) -> &str {
        "alphazero"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        let deadline = limits.deadline();
        let position = *game.position();
        if position.is_over() {
            return Err(PlayerError::GameOver);
        }
        let settings = SearchSettings {
            // Unlike Gumbel search, it can stop at any time.
            method: SearchMethod::Puct,
            simulations: self.simulations,
        };
        let found = search_position(position, &settings, &mut self.evaluator, deadline)
            .map_err(|error| PlayerError::Failed(with_causes(&error)))?;
        Ok(ChosenMove {
            column: found.column,
            evaluation: Evaluation::ExpectedScore {
                // From -1..1 to 0..1.
                percent: Percent::from_share((found.value + 1.0) / 2.0),
            },
        })
    }
}

/// What `error` says, followed by what caused it.
fn with_causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text = format!("{text}: {cause}");
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use c4_alphazero::Judgment;
    use c4_core::{Column, Position};

    use super::*;

    /// Finds every position equally good, and all its moves equally promising. Fails after
    /// `remaining` positions.
    struct NoIdea {
        remaining: usize,
    }

    #[derive(Debug, thiserror::Error)]
    #[error("it broke")]
    struct Broken;

    impl Evaluator for NoIdea {
        type Error = Broken;

        fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, Broken> {
            self.remaining = self.remaining.checked_sub(positions.len()).ok_or(Broken)?;
            let judgment = Judgment {
                policy_logits: [0.0; Column::COUNT],
                value: 0.0,
            };
            Ok(vec![judgment; positions.len()])
        }
    }

    fn player(simulations: u32, remaining: usize) -> AlphaZeroPlayer<NoIdea> {
        AlphaZeroPlayer::new(NoIdea { remaining }, NonZeroU32::new(simulations).unwrap())
    }

    fn game(moves: &str) -> Game {
        let columns = moves.chars().map(|name| name.to_string().parse().unwrap());
        Game::from_moves(columns).unwrap()
    }

    #[test]
    fn a_win_is_taken_and_expected() {
        let chosen = player(200, 1000)
            .choose_move(&game("121212"), &SearchLimits::default())
            .unwrap();
        assert_eq!(chosen.column.to_string(), "1");
        assert_eq!(
            chosen.evaluation,
            Evaluation::ExpectedScore {
                percent: Percent::from_share(1.0)
            }
        );
    }

    #[test]
    fn the_search_stops_when_the_time_is_up() {
        let limits = SearchLimits {
            move_time: Some(Duration::from_millis(20)),
            ..SearchLimits::default()
        };
        let start = Instant::now();
        player(u32::MAX, usize::MAX)
            .choose_move(&Game::new(), &limits)
            .unwrap();
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(20), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    }

    #[test]
    fn there_is_no_move_in_a_finished_game() {
        let result = player(10, 0).choose_move(&game("1212121"), &SearchLimits::default());
        assert_eq!(result, Err(PlayerError::GameOver));
    }

    #[test]
    fn a_net_that_breaks_down_is_a_failure() {
        let result = player(10, 5).choose_move(&Game::new(), &SearchLimits::default());
        assert_eq!(result, Err(PlayerError::Failed("it broke".to_owned())));
    }
}
