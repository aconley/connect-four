//! Engines that choose moves on their own threads, so that a slow one never
//! blocks the server.

use std::num::NonZeroU32;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use c4_core::IllegalMove;
use c4_net_player::AlphaZeroPlayer;
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};
use c4_referee::player_from_spec;
use tokio::sync::mpsc::UnboundedSender;

use crate::trained_net::TrainedNet;

/// How long an external engine may take to answer beyond its move time. Getting
/// ready for a game may take longer; see [`player_from_spec`].
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// An engine that the browser can choose by name.
#[derive(Clone)]
pub struct EngineOption {
    /// What the browser calls it.
    pub name: String,
    /// What it does, for the person who chooses.
    pub description: String,
    /// How to run it.
    pub engine: Engine,
}

/// How to run an engine.
#[derive(Clone)]
pub enum Engine {
    /// As [`player_from_spec`] reads it.
    Spec(String),
    /// The neural net, with a search.
    Net {
        /// The net.
        net: TrainedNet,
        /// How many positions it looks at for each move.
        playouts: NonZeroU32,
    },
}

impl Engine {
    /// Builds the player, with a seed that differs from game to game unless
    /// the spec fixes one.
    pub fn build(&self) -> anyhow::Result<Box<dyn Player>> {
        match self {
            Self::Spec(spec) => {
                let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
                let seed = since_epoch.map_or(0, |time| time.as_nanos() as u64);
                Ok(player_from_spec(spec, seed, REPLY_TIMEOUT)?)
            }
            Self::Net { net, playouts } => {
                Ok(Box::new(AlphaZeroPlayer::new(net.evaluator()?, *playouts)))
            }
        }
    }

    /// The limits on each of its moves, where `limits` are those of the server. The net has
    /// none, because its number of playouts already limits it, and is what was chosen.
    fn own_limits(&self, limits: SearchLimits) -> SearchLimits {
        match self {
            Self::Spec(_) => limits,
            Self::Net { .. } => SearchLimits::default(),
        }
    }
}

/// A position for an engine to move in.
struct Request {
    revision: u64,
    game: Game,
    least_time: Duration,
    /// Becomes true when the answer is no longer wanted.
    stop: Arc<AtomicBool>,
}

/// An engine's answer to [`EngineThread::request_move`].
pub struct Answer {
    /// The `revision` of the request.
    pub revision: u64,
    /// The legal move that the player chose, or why there is none.
    pub chosen: Result<ChosenMove, PlayerError>,
}

/// One engine playing one game on its own thread. Dropping this ends the
/// thread, and the engine with it, once the setup or move in progress is done.
/// A move in progress is told to stop.
pub struct EngineThread {
    requests: mpsc::Sender<Request>,
    /// The `stop` of the latest request.
    stop: Arc<AtomicBool>,
}

impl Drop for EngineThread {
    fn drop(&mut self) {
        self.stop();
    }
}

impl EngineThread {
    /// Starts `engine`, which gets ready for a game at once and gets `limits`
    /// for each move, unless it is the net, which has its number of playouts.
    pub fn start(engine: Engine, limits: SearchLimits, answers: UnboundedSender<Answer>) -> Self {
        let limits = engine.own_limits(limits);
        let (requests, incoming) = mpsc::channel::<Request>();
        thread::spawn(move || {
            let build = || engine.build();
            // Set up before the first request, while a human may be thinking.
            let mut player = Some(set_up(build));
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
                let chosen = choose_move(&mut player, build, &request, &limits);
                thread::sleep(request.least_time.saturating_sub(start.elapsed()));
                let revision = request.revision;
                if answers.send(Answer { revision, chosen }).is_err() {
                    return;
                }
            }
        });
        Self {
            requests,
            stop: Arc::default(),
        }
    }

    /// Says that the move asked for last is no longer wanted. An engine that can take
    /// long then stops; others finish it, and the answer is still sent.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Asks for a move in `game`. The [`Answer`] arrives on the channel given
    /// to [`start`](Self::start), marked with `revision`, after
    /// `least_time` or more. This [stops](Self::stop) the request before it.
    pub fn request_move(&mut self, revision: u64, game: Game, least_time: Duration) {
        self.stop();
        self.stop = Arc::default();
        let request = Request {
            revision,
            game,
            least_time,
            stop: Arc::clone(&self.stop),
        };
        self.requests
            .send(request)
            .expect("the thread runs until `self` is dropped");
    }
}

/// A player that is ready for its game, or why there is none.
type Ready = Result<Box<dyn Player>, PlayerError>;

/// Builds a player and gets it ready for a game.
fn set_up(build: impl FnOnce() -> anyhow::Result<Box<dyn Player>>) -> Ready {
    catch_crash(|| {
        let mut player = build().map_err(|e| PlayerError::Failed(format!("{e:#}")))?;
        player.new_game()?;
        Ok(player)
    })
}

/// Asks `player` for a move, setting it up first if there is none. A player
/// that fails, panics or chooses no legal move is dropped, because it may be
/// unusable, so the next call starts with a new one.
fn choose_move(
    player: &mut Option<Ready>,
    build: impl FnOnce() -> anyhow::Result<Box<dyn Player>>,
    request: &Request,
    limits: &SearchLimits,
) -> Result<ChosenMove, PlayerError> {
    let game = &request.game;
    let ready = player.take();
    let mut current = ready.unwrap_or_else(|| set_up(build))?;
    current.stop_when(Arc::clone(&request.stop));
    let (current, chosen) = catch_crash(|| {
        let chosen = match current.choose_move(game, limits) {
            Ok(chosen) if !game.position().is_legal(chosen.column) => {
                Err(PlayerError::Failed(IllegalMove(chosen.column).to_string()))
            }
            // Wrong, since engines are only asked while the game goes on.
            Err(PlayerError::GameOver) => Err(PlayerError::Failed(
                "it said that the game is over, but it is not".to_owned(),
            )),
            chosen => chosen,
        };
        Ok((current, chosen))
    })?;
    if !matches!(chosen, Err(PlayerError::Failed(_))) {
        *player = Some(Ok(current));
    }
    chosen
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
    use c4_core::{Column, Row};
    use c4_players::GreedyPlayer;

    use super::*;

    fn request_for(game: Game) -> Request {
        Request {
            revision: 0,
            game,
            least_time: Duration::ZERO,
            stop: Arc::default(),
        }
    }

    struct PanickingPlayer;

    impl Player for PanickingPlayer {
        fn name(&self) -> &str {
            "panicking"
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<ChosenMove, PlayerError> {
            panic!("a bug in the engine");
        }
    }

    #[test]
    fn a_player_that_panics_has_failed_and_is_replaced() {
        let request = request_for(Game::new());
        let limits = SearchLimits::default();
        let mut player = None;
        let crashed = choose_move(
            &mut player,
            || Ok(Box::new(PanickingPlayer)),
            &request,
            &limits,
        );
        assert!(matches!(crashed, Err(PlayerError::Failed(_))));
        let column = choose_move(
            &mut player,
            || Ok(Box::new(GreedyPlayer::new(0))),
            &request,
            &limits,
        );
        assert!(column.is_ok());
    }

    /// Makes the same choice in every position.
    struct StubbornPlayer {
        choice: Result<Column, PlayerError>,
    }

    impl Player for StubbornPlayer {
        fn name(&self) -> &str {
            "stubborn"
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<ChosenMove, PlayerError> {
            self.choice.clone().map(ChosenMove::without_evaluation)
        }
    }

    #[test]
    fn a_player_that_chooses_no_legal_move_has_failed_and_is_replaced() {
        let first: Column = "1".parse().unwrap();
        // Column 1 is full.
        let request = request_for(Game::from_moves([first; Row::COUNT]).unwrap());
        let limits = SearchLimits::default();
        for (choice, reason) in [
            (Ok(first), "illegal move: 1"),
            (
                Err(PlayerError::GameOver),
                "it said that the game is over, but it is not",
            ),
        ] {
            let mut player = None;
            let build = || -> anyhow::Result<Box<dyn Player>> {
                Ok(Box::new(StubbornPlayer {
                    choice: choice.clone(),
                }))
            };
            let failed = choose_move(&mut player, build, &request, &limits);
            assert_eq!(failed, Err(PlayerError::Failed(reason.to_owned())));
            assert!(player.is_none());
        }
    }

    #[test]
    fn a_player_that_is_set_up_is_not_built_again() {
        let mut player = Some(set_up(|| Ok(Box::new(GreedyPlayer::new(0)))));
        let build = || panic!("the player is already set up");
        let column = choose_move(
            &mut player,
            build,
            &request_for(Game::new()),
            &SearchLimits::default(),
        );
        assert!(column.is_ok());
    }

    #[test]
    fn a_failed_setup_is_reported_once_and_then_tried_again() {
        let request = request_for(Game::new());
        let limits = SearchLimits::default();
        let error = || anyhow::anyhow!("no such engine");
        let mut player = Some(set_up(|| Err(error())));
        let build = || -> anyhow::Result<Box<dyn Player>> { Ok(Box::new(GreedyPlayer::new(0))) };
        let failed = choose_move(&mut player, build, &request, &limits);
        assert_eq!(
            failed,
            Err(PlayerError::Failed("no such engine".to_owned()))
        );
        let column = choose_move(&mut player, build, &request, &limits);
        assert!(column.is_ok());
    }

    #[test]
    fn stopping_ends_the_long_search_of_perfect() {
        let (sender, mut answers) = tokio::sync::mpsc::unbounded_channel();
        let engine = Engine::Spec("perfect".to_owned());
        let mut thread = EngineThread::start(engine, SearchLimits::default(), sender);
        // Just after the openings, so this takes long.
        let moves = "44444326".chars().map(|m| m.to_string().parse().unwrap());
        thread.request_move(1, Game::from_moves(moves).unwrap(), Duration::ZERO);
        thread.stop();
        let answer = answers.blocking_recv().unwrap();
        assert!(matches!(answer.chosen, Err(PlayerError::Failed(_))));

        // It is usable again.
        let moves = "121212".chars().map(|m| m.to_string().parse().unwrap());
        thread.request_move(2, Game::from_moves(moves).unwrap(), Duration::ZERO);
        let answer = answers.blocking_recv().unwrap();
        assert_eq!(answer.chosen.unwrap().column, "1".parse().unwrap());
    }
}
