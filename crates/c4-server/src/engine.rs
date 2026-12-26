//! Engines that choose moves on their own threads, so that a slow one never
//! blocks the server.

use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use c4_core::{Move, Rules};
use c4_players::{Game, Player, PlayerError, Score, SearchLimits};
use c4_referee::player_from_spec;
use tokio::sync::mpsc::UnboundedSender;

/// How long an external engine may take to answer beyond its move time. Getting
/// ready for a game may take longer; see [`player_from_spec`].
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// An engine the browser can choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineOption {
    /// What the browser calls it.
    pub name: String,
    /// How to run it, as [`player_from_spec`] reads it.
    pub spec: String,
}

impl EngineOption {
    /// Builds the player, with a seed that differs from game to game unless
    /// the spec fixes one.
    pub fn build(&self) -> Result<Box<dyn Player>, String> {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
        let seed = since_epoch.map_or(0, |time| time.as_nanos() as u64);
        player_from_spec(&self.spec, seed, REPLY_TIMEOUT)
    }
}

/// A position for an engine to move in.
struct Request {
    revision: u64,
    game: Game,
    least_time: Duration,
}

/// What an engine chose.
#[derive(Debug, PartialEq)]
pub struct Choice {
    /// The move, or `None` if the player returned none.
    pub mv: Option<Move>,
    /// How the engine expects the game to end, if it says so.
    pub evaluation: Option<Score>,
}

/// An engine's answer to [`EngineThread::request_move`].
pub struct Answer {
    /// The `revision` of the request.
    pub revision: u64,
    /// What the player chose, or why it did not.
    pub choice: Result<Choice, PlayerError>,
}

/// One engine playing one game on its own thread. Dropping this ends the
/// thread, and the engine with it, once the setup or move in progress is done.
pub struct EngineThread {
    requests: mpsc::Sender<Request>,
}

impl EngineThread {
    /// Starts `engine`, which gets ready for a game of `rules` at once and gets
    /// `limits` for each move.
    pub fn start(
        engine: EngineOption,
        rules: Rules,
        limits: SearchLimits,
        answers: UnboundedSender<Answer>,
    ) -> Self {
        let (requests, incoming) = mpsc::channel::<Request>();
        thread::spawn(move || {
            let build = || engine.build();
            // Set up before the first request, while a human may be thinking.
            let mut player = Some(set_up(build, rules));
            while let Ok(mut request) = incoming.recv() {
                // Only the newest position matters: a later one means that
                // the earlier was undone.
                while let Ok(newer) = incoming.try_recv() {
                    request = newer;
                }
                // The game may have been abandoned during the setup.
                if answers.is_closed() {
                    return;
                }
                let start = Instant::now();
                let choice = choose_move(&mut player, build, &request.game, &limits);
                thread::sleep(request.least_time.saturating_sub(start.elapsed()));
                let revision = request.revision;
                if answers.send(Answer { revision, choice }).is_err() {
                    return;
                }
            }
        });
        Self { requests }
    }

    /// Asks for a move in `game`. The [`Answer`] arrives on the channel given
    /// to [`start`](Self::start), marked with `revision`, after
    /// `least_time` or more. A search already in progress is not interrupted,
    /// so the engine turns to this one after it.
    pub fn request_move(&self, revision: u64, game: Game, least_time: Duration) {
        let request = Request {
            revision,
            game,
            least_time,
        };
        self.requests
            .send(request)
            .expect("the thread runs until `self` is dropped");
    }
}

/// A player that is ready for its game, or why there is none.
type Ready = Result<Box<dyn Player>, PlayerError>;

/// Builds a player and gets it ready for a game of `rules`.
fn set_up(build: impl FnOnce() -> Result<Box<dyn Player>, String>, rules: Rules) -> Ready {
    catch_crash(|| {
        let mut player = build().map_err(PlayerError::Failed)?;
        player.new_game(rules)?;
        Ok(player)
    })
}

/// Asks `player` for a move, setting it up first if there is none. A player
/// that fails or panics is dropped, because it may be unusable, so the next
/// call starts with a new one.
fn choose_move(
    player: &mut Option<Ready>,
    build: impl FnOnce() -> Result<Box<dyn Player>, String>,
    game: &Game,
    limits: &SearchLimits,
) -> Result<Choice, PlayerError> {
    let ready = player.take();
    let mut current = ready.unwrap_or_else(|| set_up(build, game.rules()))?;
    let (current, choice) = catch_crash(|| {
        let choice = current.choose_move(game, limits).map(|mv| Choice {
            mv,
            evaluation: current.last_search().map(|report| report.score),
        });
        Ok((current, choice))
    })?;
    if !matches!(choice, Err(PlayerError::Failed(_))) {
        *player = Some(Ok(current));
    }
    choice
}

/// Runs `action`, turning a panic into a failure.
fn catch_crash<T>(action: impl FnOnce() -> Result<T, PlayerError>) -> Result<T, PlayerError> {
    // `AssertUnwindSafe` asserts that nothing left half done by a panic is seen
    // again. That holds because each `action` owns its player, so a panic drops
    // it.
    panic::catch_unwind(AssertUnwindSafe(action))
        .unwrap_or_else(|_| Err(PlayerError::Failed("the engine crashed".to_owned())))
}

#[cfg(test)]
mod tests {
    use c4_players::GreedyPlayer;

    use super::*;

    struct PanickingPlayer;

    impl Player for PanickingPlayer {
        fn name(&self) -> &str {
            "panicking"
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<Option<Move>, PlayerError> {
            panic!("a bug in the engine");
        }
    }

    #[test]
    fn a_player_that_panics_has_failed_and_is_replaced() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        let limits = SearchLimits::default();
        let mut player = None;
        let crashed = choose_move(
            &mut player,
            || Ok(Box::new(PanickingPlayer)),
            &game,
            &limits,
        );
        assert!(matches!(crashed, Err(PlayerError::Failed(_))));
        let choice = choose_move(
            &mut player,
            || Ok(Box::new(GreedyPlayer::new(0))),
            &game,
            &limits,
        );
        assert!(matches!(choice, Ok(Choice { mv: Some(_), .. })));
    }

    #[test]
    fn a_player_that_is_set_up_is_not_built_again() {
        let mut player = Some(set_up(
            || Ok(Box::new(GreedyPlayer::new(0))),
            Rules::BRITISH_SQUARES,
        ));
        let game = Game::new(Rules::BRITISH_SQUARES);
        let build = || panic!("the player is already set up");
        let choice = choose_move(&mut player, build, &game, &SearchLimits::default());
        assert!(matches!(choice, Ok(Choice { mv: Some(_), .. })));
    }

    #[test]
    fn a_failed_setup_is_reported_once_and_then_tried_again() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        let limits = SearchLimits::default();
        let mut player = Some(set_up(|| Err("no such engine".to_owned()), game.rules()));
        let build = || -> Result<Box<dyn Player>, String> { Ok(Box::new(GreedyPlayer::new(0))) };
        let failed = choose_move(&mut player, build, &game, &limits);
        assert_eq!(
            failed,
            Err(PlayerError::Failed("no such engine".to_owned()))
        );
        let choice = choose_move(&mut player, build, &game, &limits);
        assert!(matches!(choice, Ok(Choice { mv: Some(_), .. })));
    }
}
