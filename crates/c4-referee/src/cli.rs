//! Options shared by the subcommands.

use std::time::Duration;

use c4_built_in::BuiltInPlayer;
use c4_players::SearchLimits;
use clap::Args;

/// The default slack for subprocess replies, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 5;

/// The help for an option that takes a player SPEC, after `subject`, which says what
/// the player is for.
pub fn describe_spec(subject: &str) -> String {
    format!(
        "{subject}: {}, each with an optional :SEED, or cmd:<command line>",
        BuiltInPlayer::all_names()
    )
}

/// The options that say how hard players may think.
#[derive(Args)]
pub struct GameOptions {
    /// Time limit per move, in milliseconds.
    #[arg(long, value_name = "MS")]
    movetime: Option<u64>,

    /// Search depth limit, in plies.
    #[arg(long, value_name = "D")]
    depth: Option<u32>,
}

impl GameOptions {
    /// The search limits from `--movetime` and `--depth`, or `default_move_time` if
    /// neither is given: without any limit, a player might think for hours.
    pub fn limits(&self, default_move_time: Duration) -> SearchLimits {
        let move_time = self.movetime.map(Duration::from_millis);
        SearchLimits {
            move_time: move_time.or(self.depth.is_none().then_some(default_move_time)),
            depth: self.depth,
        }
    }
}
