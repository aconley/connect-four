//! The `play` subcommand: a human at the terminal against any player.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use c4_core::{Side, display_board};
use c4_players::{Game, SearchLimits};
use c4_referee::{GameRecord, Termination, play_game, player_from_spec};
use clap::{Args, ValueEnum};

use crate::cli::{DEFAULT_TIMEOUT_SECS, GameOptions, describe_spec};
use crate::human::{HumanPlayer, INPUT_ENDED};

/// The opponent's move time when neither `--movetime` nor `--depth` is given.
const DEFAULT_MOVE_TIME: Duration = Duration::from_secs(1);

/// The options of `play`.
#[derive(Args)]
pub struct PlayArgs {
    #[arg(
        long,
        value_name = "SPEC",
        help = describe_spec("The opponent")
    )]
    opponent: String,

    /// The side you play.
    #[arg(long, value_enum, default_value_t = HumanSide::First)]
    side: HumanSide,

    #[command(flatten)]
    game: GameOptions,

    /// Seed for a built-in opponent without its own.
    #[arg(long, value_name = "S", default_value_t = 0)]
    seed: u64,

    /// Append the game to PATH as one JSON line (unlike `match`, which
    /// overwrites its log).
    #[arg(long, value_name = "PATH")]
    log: Option<PathBuf>,
}

impl PlayArgs {
    /// The opponent's search limits, with [`DEFAULT_MOVE_TIME`] if none are
    /// given.
    fn limits(&self) -> SearchLimits {
        let mut limits = self.game.limits();
        if limits.move_time.is_none() && limits.depth.is_none() {
            limits.move_time = Some(DEFAULT_MOVE_TIME);
        }
        limits
    }
}

/// A `--side` value.
#[derive(Clone, Copy, ValueEnum)]
enum HumanSide {
    /// Play X and move first.
    First,
    /// Play O and move second.
    Second,
}

/// Runs the command, reading moves from stdin. Exits 0 once the game has
/// been played, including when the human resigned.
pub fn run(args: PlayArgs) -> Result<ExitCode, String> {
    let (rules, limits) = (args.game.rules(), args.limits());
    // Open the log first, so that a bad path fails before the game is played.
    let mut log = match &args.log {
        Some(path) => Some(
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .map_err(|e| format!("cannot open {}: {e}", path.display()))?,
        ),
        None => None,
    };
    let mut opponent = player_from_spec(
        &args.opponent,
        args.seed,
        Duration::from_secs(DEFAULT_TIMEOUT_SECS),
    )?;
    let mut human = HumanPlayer::new(io::stdin().lock(), io::stdout());
    let (record, human_side) = match args.side {
        HumanSide::First => {
            let record = play_game(&mut human, opponent.as_mut(), rules, &limits);
            (record, Side::First)
        }
        HumanSide::Second => {
            let record = play_game(opponent.as_mut(), &mut human, rules, &limits);
            (record, Side::Second)
        }
    };
    print_final_board(&record)?;
    println!("{}", describe_end(&record, human_side));
    if let Some(file) = &mut log {
        writeln!(file, "{}", record.to_json_line(false))
            .map_err(|e| format!("cannot write the log: {e}"))?;
    }
    Ok(ExitCode::SUCCESS)
}

fn print_final_board(record: &GameRecord) -> Result<(), String> {
    let game = Game::from_moves(record.rules, record.moves.iter().copied())
        .map_err(|e| format!("the record is inconsistent: {e}"))?;
    let (first, second) = (
        game.position().pieces(Side::First),
        game.position().pieces(Side::Second),
    );
    println!("\n{}", display_board(first, second));
    println!("X ({}) vs O ({})", record.first, record.second);
    Ok(())
}

/// Says how the game ended, to the human who played `human_side`.
fn describe_end(record: &GameRecord, human_side: Side) -> String {
    match (record.termination, record.winner) {
        (Termination::Normal, Some(winner)) => format!(
            "Game over: {} wins by {} (margin {:+} for X).",
            side_name(winner),
            record.margin.unwrap_or(0).abs(),
            record.margin.unwrap_or(0)
        ),
        (Termination::Normal, None) => "Game over: a draw.".to_owned(),
        (Termination::Resigned, Some(winner)) if winner == human_side => {
            "Your opponent resigned. You win.".to_owned()
        }
        (Termination::Resigned, _) => "You resigned.".to_owned(),
        // Only the human's own failure, so that the opponent wins, can be
        // the end of the human's input.
        (Termination::PlayerFailure, Some(winner))
            if winner != human_side && record.reason.as_deref() == Some(INPUT_ENDED) =>
        {
            "Input ended; game abandoned.".to_owned()
        }
        (_, winner) => format!(
            "Game ended early ({}): {}. {} wins.",
            record.termination,
            record.reason.as_deref().unwrap_or("no reason given"),
            winner.map_or("Nobody", side_name)
        ),
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::First => "X (first)",
        Side::Second => "O (second)",
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::{Cli, Command};

    fn parse(options: &[&str]) -> PlayArgs {
        let base = ["c4-referee", "play", "--opponent", "greedy"];
        let cli = Cli::try_parse_from(base.iter().chain(options)).unwrap();
        let Command::Play(args) = cli.command else {
            panic!("not parsed as `play`");
        };
        args
    }

    #[test]
    fn omitted_options_take_their_defaults() {
        let args = parse(&[]);
        assert!(matches!(args.side, HumanSide::First));
        assert_eq!(args.seed, 0);
        assert!(args.log.is_none());
        assert_eq!(args.limits().move_time, Some(DEFAULT_MOVE_TIME));
        assert_eq!(args.limits().depth, None);
    }

    #[test]
    fn a_given_limit_replaces_the_default_move_time() {
        let limits = parse(&["--depth", "3"]).limits();
        assert_eq!((limits.move_time, limits.depth), (None, Some(3)));
        let limits = parse(&["--movetime", "20"]).limits();
        assert_eq!(limits.move_time, Some(Duration::from_millis(20)));
    }
}
