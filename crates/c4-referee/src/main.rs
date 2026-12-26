//! `c4-referee`: runs Connect 4 matches, or a game against you at the
//! terminal. Subcommands: `match`, `tournament`, `play`.

mod cli;
mod human;
mod match_command;
mod play_command;
mod tournament_command;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::match_command::MatchArgs;
use crate::play_command::PlayArgs;
use crate::tournament_command::TournamentArgs;

/// Runs Connect 4 matches, or a game against you at the terminal
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Play a series of games between two players and log them
    ///
    /// The players alternate who moves first, and the totals are printed at the
    /// end. A player SPEC is the name of a built-in player, which may take a seed, as
    /// in `random:7`, or `cmd:<command line>` for an engine subprocess; in the
    /// command line, an argument that contains spaces or backslashes needs quotes, as in a shell.
    /// `perfect` solves the game before the first one starts, which takes about ten
    /// seconds for Connect 4.
    ///
    /// A subprocess that crashes, sends garbage or times out forfeits that game
    /// and every remaining one. If any game ends that way, a warning is printed
    /// and the exit status is 1. A resignation is an ordinary loss.
    #[command(verbatim_doc_comment)]
    Match(MatchArgs),

    /// Rate several players, and grade their moves against perfect play
    ///
    /// Every player meets every other in a series of games, taking turns to move
    /// first. The table that is printed at the end has the best player on top:
    ///
    /// - Elo: the player's rating, worked out from the results. A player rated 200
    ///   points above another is expected to score about 76% against it, counting
    ///   a draw as half a win. The average is 0, so compare ratings only within one
    ///   table.
    /// - mistakes: how many of the player's moves gave points away, compared with
    ///   perfect play. Passes are not counted.
    /// - points lost/move: how many points a move gave away on average.
    ///
    /// To grade the moves, the game is solved first, which takes about ten seconds
    /// for Connect 4.
    ///
    /// A player SPEC is the same as for `match`, and failures are handled in the
    /// same way.
    #[command(verbatim_doc_comment)]
    Tournament(TournamentArgs),

    /// Play a game at the terminal against a player
    ///
    /// Plays one game against a player SPEC: the name of a built-in player, which may
    /// take a seed, as in `random:7`, or `cmd:<command line>` for an engine subprocess.
    /// `perfect` solves the game before it starts, which takes about ten seconds for
    /// Connect 4. Enter moves like `c3`; `help` lists the commands, and `quit`
    /// or `resign` gives up the game. You pass automatically when you have no
    /// placement. X moves first.
    #[command(
        verbatim_doc_comment,
        after_help = "--movetime and --depth limit the opponent only. It gets 1000 ms per move \
                      unless either of them is given."
    )]
    Play(PlayArgs),
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Match(args) => match_command::run(args),
        Command::Tournament(args) => tournament_command::run(args),
        Command::Play(args) => play_command::run(args),
    };
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("c4-referee: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_definition_is_consistent() {
        Cli::command().debug_assert();
    }
}
