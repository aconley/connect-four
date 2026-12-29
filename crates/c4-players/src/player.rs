use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_with::{DurationMilliSeconds, serde_as};

use crate::{ChosenMove, Deadline, Game};

/// Limits on how much effort a player may spend on one move.
///
/// Players that do not search ignore these. Build one with struct update
/// syntax: `SearchLimits { depth: Some(8), ..SearchLimits::default() }`.
///
/// In JSON, such as `{"move_time_ms":1000,"depth":8}`, a limit that is not set
/// is left out, and the time is in whole milliseconds.
#[serde_as]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchLimits {
    /// The most time to spend on the move, or `None` for no limit.
    #[serde_as(as = "Option<DurationMilliSeconds>")]
    #[serde(rename = "move_time_ms", skip_serializing_if = "Option::is_none")]
    pub move_time: Option<Duration>,
    /// The deepest search, in plies (one side's turn each), or `None` for no
    /// limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
}

impl SearchLimits {
    /// When the time for a move is up, if the player starts thinking now.
    pub fn deadline(&self) -> Deadline {
        self.move_time.map_or(Deadline::Never, Deadline::after)
    }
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
    /// The game is already over, so there is no move to choose. Nobody should ask then.
    #[error("there is no move to choose, because the game is over")]
    GameOver,
}

/// Something that chooses moves: a simple heuristic, a search engine, or a
/// wrapper around a human or a subprocess.
///
/// Every method that talks to the player can fail, because some players
/// (humans, subprocesses) can resign or break down at any time. After
/// [`PlayerError::Resigned`] or [`PlayerError::GameOver`] the player remains
/// usable and [`new_game`](Player::new_game) starts afresh; after
/// [`PlayerError::Failed`], later calls may keep failing.
pub trait Player {
    /// A short name for logs and result tables.
    fn name(&self) -> &str;

    /// Called before each new game, so that the player can get ready and drop
    /// anything it remembers from the previous game. Slow preparation belongs
    /// here rather than in the first [`choose_move`](Self::choose_move), whose
    /// time may be limited. Does nothing by default.
    fn new_game(&mut self) -> Result<(), PlayerError> {
        Ok(())
    }

    /// Gives the player a flag that becomes true when nobody waits for its move any
    /// more. A [`choose_move`](Self::choose_move) in progress should then return soon,
    /// and may fail. Does nothing by default, which is fine for players that never take
    /// long.
    fn stop_when(&mut self, _stop: Arc<AtomicBool>) {}

    /// Chooses a move for the side to move in `game`. The error is
    /// [`PlayerError::GameOver`] exactly when the game is already over.
    ///
    /// A returned move must be legal in the current position. Takes the whole
    /// [`Game`] rather than just its position so that a player can reuse work
    /// from earlier moves.
    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_written_in_milliseconds_and_read_back() {
        let limits = SearchLimits {
            move_time: Some(Duration::from_millis(1500)),
            depth: Some(8),
        };
        let json = r#"{"move_time_ms":1500,"depth":8}"#;
        assert_eq!(serde_json::to_string(&limits).unwrap(), json);
        assert_eq!(serde_json::from_str::<SearchLimits>(json).unwrap(), limits);
    }

    #[test]
    fn unset_limits_are_left_out() {
        let none = SearchLimits::default();
        assert_eq!(serde_json::to_string(&none).unwrap(), "{}");
        assert_eq!(serde_json::from_str::<SearchLimits>("{}").unwrap(), none);
    }

    #[test]
    fn unknown_limits_and_fractions_are_rejected() {
        for json in [r#"{"nodes":1}"#, r#"{"move_time_ms":1.5}"#] {
            assert!(
                serde_json::from_str::<SearchLimits>(json).is_err(),
                "{json}"
            );
        }
    }
}
