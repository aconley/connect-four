//! What the subcommands share: options, and how tables are printed.

use std::time::Duration;

use c4_built_in::BuiltInPlayer;
use c4_players::SearchLimits;
use clap::Args;

/// The default slack for subprocess replies, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 5;

/// The time per move in the commands that ask for thousands of moves, when neither
/// `--movetime` nor `--depth` is given.
pub const DEFAULT_MOVE_TIME: Duration = Duration::from_millis(20);

/// The help for an option that takes a player SPEC, after `subject`, which says what
/// the player is for.
pub fn describe_spec(subject: &str) -> String {
    format!(
        "{subject}: {}, each with an optional :SEED, or [NAME=]cmd:<command line>",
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

/// Prints a table with its columns lined up: the first to the left, the others to the
/// right.
pub fn print_table<const COLUMNS: usize>(
    header: [&str; COLUMNS],
    rows: impl IntoIterator<Item = [String; COLUMNS]>,
) {
    let mut lines = vec![header.map(str::to_owned)];
    lines.extend(rows);
    let widths: [usize; COLUMNS] = std::array::from_fn(|column| {
        let widths = lines.iter().map(|line| line[column].chars().count());
        widths.max().unwrap_or(0)
    });
    for line in &lines {
        print!("{:<width$}", line[0], width = widths[0]);
        for (cell, width) in line.iter().zip(widths).skip(1) {
            print!("  {cell:>width$}");
        }
        println!();
    }
}
