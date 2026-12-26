//! The `tournament` subcommand.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, bail};
use c4_core::Side;
use c4_referee::{
    GameRecord, MAX_OPENING_MOVES, Standing, Termination, TournamentSettings, player_from_spec,
    run_tournament,
};
use clap::Args;
use clap::builder::RangedU64ValueParser;

use crate::cli::{DEFAULT_TIMEOUT_SECS, GameOptions, describe_spec};

/// The time per move when neither `--movetime` nor `--depth` is given: short, since a
/// tournament has thousands of moves.
const DEFAULT_MOVE_TIME: Duration = Duration::from_millis(20);

/// The options of `tournament`.
#[derive(Args)]
pub struct TournamentArgs {
    #[arg(
        value_name = "SPEC",
        required = true,
        num_args = 2..,
        help = describe_spec("The players, at least two")
    )]
    players: Vec<String>,

    /// Number of games between every two players.
    #[arg(
        long,
        value_name = "N",
        default_value_t = 100,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    games: u32,

    /// How many random moves each game opens with, 0 to 6.
    #[arg(
        long,
        value_name = "N",
        default_value_t = 4,
        value_parser = RangedU64ValueParser::<usize>::new().range(..=MAX_OPENING_MOVES as u64)
    )]
    opening_moves: usize,

    #[command(flatten)]
    game: GameOptions,

    /// Slack for subprocess replies, in seconds. The handshake and getting ready
    /// for a game get T; `choose` gets the movetime plus T, or no limit when
    /// there is only a depth limit.
    #[arg(long, value_name = "T", default_value_t = DEFAULT_TIMEOUT_SECS)]
    timeout_secs: u64,

    /// Seed for the random openings. It is also the base seed for built-in
    /// players without their own: the first gets S, the second S+1, and so on.
    #[arg(long, value_name = "S", default_value_t = 0)]
    seed: u64,

    /// Write one JSON object per game to PATH (JSON Lines).
    #[arg(long, value_name = "PATH")]
    log: Option<PathBuf>,
}

/// Runs the command. Succeeds with exit status 1 if a player failed.
pub fn run(args: TournamentArgs) -> anyhow::Result<ExitCode> {
    let timeout = Duration::from_secs(args.timeout_secs);
    let mut players = Vec::new();
    for (spec, index) in args.players.iter().zip(0..) {
        let seed = args.seed.wrapping_add(index);
        players.push(player_from_spec(spec, seed, timeout)?);
    }
    // The table and the log tell players apart by name.
    let mut names = HashSet::new();
    if let Some(player) = players.iter().find(|player| !names.insert(player.name())) {
        bail!(
            "{} is listed twice; a built-in player can be listed again with another seed",
            player.name()
        );
    }
    let mut log = GameLog::create(args.log.as_deref())?;
    let settings = TournamentSettings {
        games_per_pairing: args.games,
        opening_moves: args.opening_moves,
        seed: args.seed,
        limits: args.game.limits(DEFAULT_MOVE_TIME),
    };
    let mut standings = run_tournament(&mut players, &settings, |record| log.add(record));
    standings.sort_by(|a, b| b.elo.total_cmp(&a.elo));
    print_standings(&standings);
    log.finish()
}

fn print_standings(standings: &[Standing]) {
    print_table(
        ["player", "Elo", "wins", "draws", "losses"],
        standings.iter().map(|Standing { tally, elo }| {
            [
                tally.name.clone(),
                format!("{elo:+.0}"),
                tally.wins.to_string(),
                tally.draws.to_string(),
                tally.losses.to_string(),
            ]
        }),
    );
}

/// Prints a table with its columns lined up: the first to the left, the others to the
/// right.
fn print_table<const COLUMNS: usize>(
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

/// Follows the games of a tournament as they finish: writes them to the `--log`
/// file, if there is one, and counts those that a player's failure ended.
struct GameLog {
    file: Option<BufWriter<File>>,
    error: Option<std::io::Error>,
    games: u32,
    failures: u32,
    /// Why the first of the `failures` happened.
    first_failure: Option<String>,
}

impl GameLog {
    /// Creates the file at `path`, if there is one.
    fn create(path: Option<&Path>) -> anyhow::Result<Self> {
        let file = match path {
            Some(path) => {
                let file = File::create(path)
                    .with_context(|| format!("cannot create {}", path.display()))?;
                Some(BufWriter::new(file))
            }
            None => None,
        };
        Ok(Self {
            file,
            error: None,
            games: 0,
            failures: 0,
            first_failure: None,
        })
    }

    /// Adds a finished game. If it cannot be written, [`finish`](Self::finish)
    /// says so.
    fn add(&mut self, record: &GameRecord) {
        self.games += 1;
        if record.termination == Termination::PlayerFailure {
            self.failures += 1;
            self.first_failure.get_or_insert_with(|| {
                let loser = match record.winner {
                    Some(Side::First) => &record.second,
                    _ => &record.first,
                };
                let reason = record.reason.as_deref().unwrap_or("no reason given");
                format!("{loser}: {reason}")
            });
        }
        if let Some(file) = &mut self.file
            && let Err(e) = serde_json::to_writer(&mut *file, record)
                .map_err(std::io::Error::from)
                .and_then(|()| writeln!(file))
                .and_then(|()| file.flush())
        {
            self.error.get_or_insert(e);
        }
    }

    /// Ends the command after its last game. Warns and returns exit status 1 if a
    /// player failed.
    fn finish(self) -> anyhow::Result<ExitCode> {
        if let Some(e) = self.error {
            return Err(e).context("cannot write the log");
        }
        if let Some(first_failure) = self.first_failure {
            eprintln!(
                "c4-referee: warning: a player failed in {} of {} games; a failed \
                 subprocess forfeits every remaining game. The first failure was {first_failure}",
                self.failures, self.games
            );
            return Ok(ExitCode::FAILURE);
        }
        Ok(ExitCode::SUCCESS)
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::{Cli, Command};

    fn move_time(options: &[&str]) -> Option<Duration> {
        let base = ["c4-referee", "tournament", "random", "hard"];
        let cli = Cli::try_parse_from(base.iter().chain(options)).unwrap();
        let Command::Tournament(args) = cli.command else {
            panic!("not parsed as `tournament`");
        };
        args.game.limits(DEFAULT_MOVE_TIME).move_time
    }

    #[test]
    fn moves_have_a_time_limit_unless_there_is_a_depth_limit() {
        assert_eq!(move_time(&[]), Some(DEFAULT_MOVE_TIME));
        assert_eq!(move_time(&["--depth", "3"]), None);
        assert_eq!(
            move_time(&["--movetime", "5"]),
            Some(Duration::from_millis(5))
        );
    }
}
