//! The player that searches with a neural net.

use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use c4_alphazero::{Evaluator, GameSearch, Judgment};
use c4_core::Position;
use c4_players::{ChosenMove, Evaluation, Game, Percent, Player, PlayerError, SearchLimits};

/// Plays the way AlphaZero does: a tree search, guided by an [`Evaluator`] such as
/// [`NetEvaluator`](crate::NetEvaluator).
///
/// The search looks at a number of positions, or at fewer if the time is up before, which it
/// checks between two positions. A limit on the depth has no effect, because the search looks
/// much further ahead after some moves than after others.
///
/// What it has found out about the positions that can still come up, it keeps for its next move.
///
/// It makes no random choices: without a time limit, the same requests since the start of a
/// game always get the same moves. With its move it says what score it expects, or how the
/// game ends, once it has seen that for certain.
pub struct AlphaZeroPlayer<E> {
    evaluator: StoppableEvaluator<E>,
    search: GameSearch,
}

impl<E: Evaluator> AlphaZeroPlayer<E> {
    /// Creates a player that looks at up to `simulations` more positions for each move, after
    /// the one that it moves in.
    pub fn new(evaluator: E, simulations: NonZeroU32) -> Self {
        Self {
            evaluator: StoppableEvaluator {
                evaluator,
                stop: Arc::default(),
            },
            search: GameSearch::new(simulations),
        }
    }
}

impl<E: Evaluator<Error: Error + 'static>> Player for AlphaZeroPlayer<E> {
    fn name(&self) -> &str {
        "alphazero"
    }

    fn new_game(&mut self) -> Result<(), PlayerError> {
        // Otherwise the moves would depend on the games before.
        self.search.forget();
        Ok(())
    }

    fn stop_when(&mut self, stop: Arc<AtomicBool>) {
        self.evaluator.stop = stop;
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
        let found = self
            .search
            .best_move(position, &mut self.evaluator, deadline)
            .map_err(|error| PlayerError::Failed(with_causes(&error)))?;
        Ok(ChosenMove {
            column: found.column,
            evaluation: match found.proven {
                Some(result) => Evaluation::Certain(result),
                None => Evaluation::ExpectedScore {
                    // From -1..1 to 0..1.
                    percent: Percent::from_share((found.value + 1.0) / 2.0),
                },
            },
        })
    }
}

/// An evaluator that fails once it is told to stop, which ends the search that uses it.
struct StoppableEvaluator<E> {
    evaluator: E,
    /// See [`Player::stop_when`].
    stop: Arc<AtomicBool>,
}

/// Why there is no judgment.
#[derive(Debug, thiserror::Error)]
enum StoppableError<E> {
    #[error("stopped")]
    Stopped,
    #[error(transparent)]
    Evaluator(E),
}

impl<E: Evaluator> Evaluator for StoppableEvaluator<E> {
    type Error = StoppableError<E::Error>;

    fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, Self::Error> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(StoppableError::Stopped);
        }
        self.evaluator
            .evaluate(positions)
            .map_err(StoppableError::Evaluator)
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

    use c4_core::Column;
    use c4_players::ForcedResult;

    use super::*;

    /// Finds every position equally good, and all its moves equally promising. Fails after
    /// `remaining` positions.
    struct NoIdea {
        remaining: usize,
    }

    #[derive(Debug, thiserror::Error)]
    #[error("it broke")]
    struct Broken(#[source] Cause);

    #[derive(Debug, thiserror::Error)]
    #[error("no more positions")]
    struct Cause;

    impl Evaluator for NoIdea {
        type Error = Broken;

        fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, Broken> {
            self.remaining = self
                .remaining
                .checked_sub(positions.len())
                .ok_or(Broken(Cause))?;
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
        moves.parse().unwrap()
    }

    #[test]
    fn a_win_is_taken_and_certain() {
        let chosen = player(200, 1000)
            .choose_move(&game("121212"), &SearchLimits::default())
            .unwrap();
        assert_eq!(chosen.column.to_string(), "1");
        assert_eq!(
            chosen.evaluation,
            Evaluation::Certain(ForcedResult::Win { moves: 1 })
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
    fn a_position_is_not_judged_again_until_the_next_game() {
        // Each request looks at one more move, and the first also at the position itself.
        let mut player = player(/*simulations=*/ 1, /*remaining=*/ 4);
        let choose = |player: &mut AlphaZeroPlayer<NoIdea>| {
            player.choose_move(&Game::new(), &SearchLimits::default())
        };
        choose(&mut player).unwrap();
        choose(&mut player).unwrap();
        // One is left, but after this it needs two again.
        player.new_game().unwrap();
        assert_eq!(
            choose(&mut player),
            Err(PlayerError::Failed(
                "it broke: no more positions".to_owned()
            ))
        );
    }

    #[test]
    fn the_search_stops_when_nobody_waits_for_it() {
        let mut player = player(u32::MAX, usize::MAX);
        let stop = Arc::new(AtomicBool::new(false));
        player.stop_when(Arc::clone(&stop));
        let result = std::thread::scope(|scope| {
            let search = scope.spawn(|| player.choose_move(&Game::new(), &SearchLimits::default()));
            std::thread::sleep(Duration::from_millis(20));
            stop.store(true, Ordering::Relaxed);
            search.join().unwrap()
        });
        assert_eq!(result, Err(PlayerError::Failed("stopped".to_owned())));
    }

    #[test]
    fn there_is_no_move_in_a_finished_game() {
        let result = player(10, 0).choose_move(&game("1212121"), &SearchLimits::default());
        assert_eq!(result, Err(PlayerError::GameOver));
    }

    #[test]
    fn a_net_that_breaks_down_is_a_failure_with_its_causes() {
        let result = player(10, 5).choose_move(&Game::new(), &SearchLimits::default());
        assert_eq!(
            result,
            Err(PlayerError::Failed(
                "it broke: no more positions".to_owned()
            ))
        );
    }
}
