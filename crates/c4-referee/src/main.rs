//! `c4-referee`: compares Connect 4 players in a tournament, or runs a game
//! against you at the terminal. Subcommands: `play`, `tournament`.

mod cli;
mod human;
mod play_command;
mod tournament_command;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::play_command::PlayArgs;
use crate::tournament_command::TournamentArgs;

/// Compares Connect 4 players, or runs a game against you at the terminal
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Play games between every two of several players and rate them
    ///
    /// Every player meets every other in a series of games. The games come in
    /// pairs: both games of a pair open with the same few random moves, and the
    /// players swap sides. The table that is printed at the end has the best
    /// player on top. Its Elo column is the player's rating, worked out from the
    /// results. A player rated 200 points above another is expected to score
    /// about 76% against it, counting a draw as half a win. The average is 0, so
    /// compare ratings only within one table.
    ///
    /// A player SPEC is the name of a built-in player, which may take a seed, as
    /// in `random:7`, or `cmd:<command line>` for an engine subprocess; in the
    /// command line, an argument that contains spaces or backslashes needs
    /// quotes, as in a shell.
    ///
    /// A subprocess that crashes, sends garbage or times out forfeits that game
    /// and every remaining one. If any game ends that way, a warning is printed
    /// and the exit status is 1. A resignation is an ordinary loss.
    #[command(
        verbatim_doc_comment,
        after_help = "Players get 20 ms per move unless --movetime or --depth is given."
    )]
    Tournament(TournamentArgs),

    /// Play a game at the terminal against a player
    ///
    /// Plays one game against a player SPEC: the name of a built-in player, which may
    /// take a seed, as in `random:7`, or `cmd:<command line>` for an engine subprocess.
    /// Enter a column, 1 to 7; `help` lists the commands, and `quit` or `resign`
    /// gives up the game. X moves first.
    #[command(
        verbatim_doc_comment,
        after_help = "--movetime and --depth limit the opponent only. It gets 1000 ms per move \
                      unless either of them is given."
    )]
    Play(PlayArgs),
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Tournament(args) => tournament_command::run(args),
        Command::Play(args) => play_command::run(args),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("c4-referee: {error:#}");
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
