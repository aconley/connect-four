//! Options shared by the subcommands.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use c4_built_in::BuiltInPlayer;
use c4_core::Rules;
use c4_players::{RulesPreset, SearchLimits};
use c4_referee::{GameRecord, Termination};
use clap::Args;

/// The default slack for subprocess replies, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 5;

/// The most slack that can be asked for: a day. The end of a far longer wait would be too
/// late for the clock to express.
const MAX_TIMEOUT_SECS: u64 = 24 * 60 * 60;

/// The help for an option that takes a player SPEC, after `subject`, which says what
/// the player is for.
pub fn describe_spec(subject: &str) -> String {
    let names: Vec<_> = BuiltInPlayer::all().iter().map(|p| p.name()).collect();
    format!(
        "{subject}: {}, each with an optional :SEED, or cmd:<command line>",
        names.join(", ")
    )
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

/// The options that say which game is played and how hard players may think.
#[derive(Args)]
pub struct GameOptions {
    /// The rules to play by.
    #[arg(long = "rules", value_name = "RULES", value_enum, default_value_t = RulesPreset::Squares)]
    preset: RulesPreset,

    /// Komi, overriding the default of the chosen rules.
    #[arg(long, value_name = "K", allow_negative_numbers = true)]
    komi: Option<i8>,

    /// Time limit per move, in milliseconds.
    #[arg(long, value_name = "MS")]
    movetime: Option<u64>,

    /// Search depth limit, in plies.
    #[arg(long, value_name = "D")]
    depth: Option<u32>,
}

impl GameOptions {
    /// The chosen rules, with `--komi` replacing their default komi if given.
    pub fn rules(&self) -> Rules {
        let rules = self.preset.rules();
        Rules {
            komi: self.komi.unwrap_or(rules.komi),
            ..rules
        }
    }

    /// The search limits from `--movetime` and `--depth`.
    pub fn limits(&self) -> SearchLimits {
        SearchLimits {
            move_time: self.movetime.map(Duration::from_millis),
            depth: self.depth,
        }
    }
}

/// The options of the commands that play many games between players given by
/// their specs.
#[derive(Args)]
pub struct SeriesOptions {
    #[command(flatten)]
    pub game: GameOptions,

    /// Slack for subprocess replies, in seconds. The handshake and quick
    /// commands get T; getting ready for a game gets at least a minute; `choose`
    /// gets the movetime plus T, or no limit when there is no movetime.
    #[arg(long, value_name = "T", default_value_t = DEFAULT_TIMEOUT_SECS,
          value_parser = clap::value_parser!(u64).range(..=MAX_TIMEOUT_SECS))]
    pub timeout_secs: u64,

    /// Base seed for built-in players without their own: the first gets S, the
    /// second S+1, and so on.
    #[arg(long, value_name = "S", default_value_t = 0)]
    pub seed: u64,

    /// Write one JSON object per game to PATH (JSON Lines).
    #[arg(long, value_name = "PATH")]
    pub log: Option<PathBuf>,

    /// Include per-move times in the log.
    #[arg(long)]
    pub log_times: bool,
}

impl SeriesOptions {
    /// The `--timeout-secs` as a duration.
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_secs)
    }
}

/// Follows the games of a command as they finish: writes them to the `--log`
/// file, if there is one, and counts those that a player's failure ended.
pub struct GameLog {
    file: Option<BufWriter<File>>,
    with_times: bool,
    error: Option<std::io::Error>,
    games: u32,
    failures: u32,
}

impl GameLog {
    /// Creates the file that `options` name.
    pub fn create(options: &SeriesOptions) -> Result<Self, String> {
        let file = match &options.log {
            Some(path) => {
                let file = File::create(path)
                    .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
                Some(BufWriter::new(file))
            }
            None => None,
        };
        Ok(Self {
            file,
            with_times: options.log_times,
            error: None,
            games: 0,
            failures: 0,
        })
    }

    /// Adds a finished game. If it cannot be written, [`finish`](Self::finish)
    /// says so.
    pub fn add(&mut self, record: &GameRecord) {
        self.games += 1;
        if record.termination == Termination::PlayerFailure {
            self.failures += 1;
        }
        if let Some(file) = &mut self.file
            && let Err(e) = writeln!(file, "{}", record.to_json_line(self.with_times))
                .and_then(|()| file.flush())
        {
            self.error.get_or_insert(e);
        }
    }

    /// Ends the command after its last game. Warns and returns exit status 1 if a
    /// player failed.
    pub fn finish(self) -> Result<ExitCode, String> {
        if let Some(e) = self.error {
            return Err(format!("cannot write the log: {e}"));
        }
        if self.failures > 0 {
            eprintln!(
                "c4-referee: warning: a player failed in {} of {} games (see the log \
                 for reasons); a failed subprocess forfeits every remaining game",
                self.failures, self.games
            );
            return Ok(ExitCode::FAILURE);
        }
        Ok(ExitCode::SUCCESS)
    }
}
