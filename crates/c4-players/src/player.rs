use std::time::Duration;

use c4_core::{Move, Rules};

use crate::Game;

/// Limits on how much effort a player may spend on one move.
///
/// Players that do not search ignore these. Build one with struct update
/// syntax: `SearchLimits { depth: Some(8), ..SearchLimits::default() }`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchLimits {
    /// The most time to spend on the move, or `None` for no limit.
    pub move_time: Option<Duration>,
    /// The deepest search, in plies (one side's turn each, passes included),
    /// or `None` for no limit.
    pub depth: Option<u32>,
}

/// A prediction of the final margin, in points after komi. Positive favors the
/// first player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// The predicted margin.
    pub points: f32,
    /// Whether this is certain to be the result of perfect play, and not an
    /// estimate.
    pub exact: bool,
}

/// What a player found when it searched for a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchReport {
    /// How many plies ahead its last finished search looked. What the player
    /// remembers from earlier moves can make it certain of the result early, so
    /// this may be small.
    pub depth: u32,
    /// How many positions it searched, which can be none for the same reason.
    pub nodes: u64,
    /// How long it took.
    pub time: Duration,
    /// How it expects the game to end.
    pub score: Score,
}

/// Why a player did not choose a move.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PlayerError {
    /// The player gave up the game, for example a human who typed `resign`.
    #[error("the player resigned")]
    Resigned,
    /// The player could not go on: a subprocess that crashed or broke the
    /// protocol, a closed input, and so on. Holds a short reason for logs.
    #[error("the player failed: {0}")]
    Failed(String),
}

/// Something that chooses moves: a simple heuristic, a search engine, or a
/// wrapper around a human or a subprocess.
///
/// Every method that talks to the player can fail, because some players
/// (humans, subprocesses) can resign or break down at any time. Players
/// that cannot fail simply always return `Ok`. After
/// [`PlayerError::Resigned`] the player remains usable and
/// [`new_game`](Player::new_game) starts afresh; after
/// [`PlayerError::Failed`], later calls may keep failing.
pub trait Player {
    /// A short name for logs and result tables.
    fn name(&self) -> &str;

    /// Called before each new game, so that the player can get ready for `rules`
    /// and drop anything it remembers from the previous game. Slow preparation
    /// belongs here rather than in the first [`choose_move`](Self::choose_move),
    /// whose time may be limited. Keep its result for later games under the same
    /// rules. Does nothing by default.
    fn new_game(&mut self, rules: Rules) -> Result<(), PlayerError> {
        let _ = rules;
        Ok(())
    }

    /// Chooses a move for the side to move in `game`, or returns `Ok(None)`
    /// exactly when the game is already over.
    ///
    /// A returned move must be legal in the current position: a pass
    /// exactly when no placement is legal. Takes the whole [`Game`] rather
    /// than just its position so that a player can reuse work from earlier
    /// moves.
    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError>;

    /// What the player found while choosing its last move, or `None` if it does
    /// not say. A player that wraps another must pass this on.
    fn last_search(&self) -> Option<SearchReport> {
        None
    }
}
