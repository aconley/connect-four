//! `c4-referee`: compares Connect 4 players in a tournament, or runs a game
//! against you at the terminal, or grades players on solved positions. Subcommands:
//! `play`, `tournament`, `grade`.

mod cli;
mod grade_command;
mod human;
mod play_command;
mod tournament_command;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::grade_command::GradeArgs;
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
    /// quotes, as in a shell. `<name>=cmd:<command line>` gives it a short name
    /// for the table.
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
    /// take a seed, as in `random:7`, or `[<name>=]cmd:<command line>` for an engine
    /// subprocess. Enter a column, 1 to 7; `help` lists the commands, and `quit` or `resign`
    /// gives up the game. X moves first.
    #[command(
        verbatim_doc_comment,
        after_help = "--movetime and --depth limit the opponent only. It gets 1000 ms per move \
                      unless either of them is given."
    )]
    Play(PlayArgs),

    /// Measure how often players give away a win or a draw
    ///
    /// Each player is asked for its move in every one of a set of solved positions. A
    /// move is a mistake if it turns a win into a draw or a loss, or a draw into a
    /// loss. It is exact if no move is better: it wins as soon, or loses as late, as
    /// can be done. The table that is printed has the share of moves without a
    /// mistake, over all positions and by the number of pieces on the board, and the
    /// share of exact ones. The best player is on top.
    ///
    /// A player SPEC is as in `tournament`.
    #[command(
        verbatim_doc_comment,
        after_help = "Players get 20 ms per move unless --movetime or --depth is given.\n\n\
                      The players run at the same time, one on each core. `perfect` uses all \
                      cores, so grade it by itself if others have a time limit."
    )]
    Grade(GradeArgs),
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Tournament(args) => tournament_command::run(args),
        Command::Play(args) => play_command::run(args),
        Command::Grade(args) => grade_command::run(args),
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
