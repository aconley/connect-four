//! `c4-solver`: solves Connect 4 positions, and makes the files of scores that are
//! used elsewhere. Subcommands: `openings`, `query`, `graded-positions`.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Context, ensure};
use c4_core::{Column, Position};
use c4_players::{Game, RandomPlayer};
use c4_solver::{Score, Solver, generate_openings, grade_random_positions};
use clap::builder::RangedU64ValueParser;
use clap::{Parser, Subcommand};

/// Solves Connect 4 positions under perfect play
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Work out the scores of the first moves, which are built into the programs
    ///
    /// Positions already in the file are not searched again, so this can be stopped and
    /// run again. It takes long.
    Openings {
        /// The file, crates/c4-solver/openings.bin for the one that is built in.
        file: PathBuf,
        /// Cover the positions with up to this many pieces.
        #[arg(
            long,
            value_name = "N",
            default_value_t = 6,
            value_parser = RangedU64ValueParser::<usize>::new().range(..=8)
        )]
        pieces: usize,
    },
    /// Show what each move is worth in a position
    Query {
        /// The columns of the moves that lead to the position, such as 4453 for column 4
        /// twice, then 5, then 3.
        moves: String,
    },
    /// Write random positions with the score of every move
    ///
    /// There are as many for each number of pieces from 4 to 39. Those with few
    /// pieces take long.
    GradedPositions {
        /// The file to write, one JSON object per line.
        output: PathBuf,
        /// How many positions for each number of pieces.
        #[arg(
            long,
            value_name = "N",
            default_value_t = 36,
            value_parser = RangedU64ValueParser::<usize>::new().range(1..=200)
        )]
        per_count: usize,
        /// Seed for the random moves.
        #[arg(long, value_name = "S", default_value_t = 0)]
        seed: u64,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Openings { file, pieces } => openings(&file, pieces),
        Command::Query { moves } => query(&moves),
        Command::GradedPositions {
            output,
            per_count,
            seed,
        } => graded_positions(&output, per_count, seed),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("c4-solver: {error:#}");
            ExitCode::from(2)
        }
    }
}

/// Runs `openings`: adds the scores of the positions with up to `pieces` pieces to
/// `file`, and shows on standard error how far it is.
fn openings(file: &Path, pieces: usize) -> anyhow::Result<()> {
    let start = Instant::now();
    generate_openings(file, pieces, |progress| {
        eprintln!(
            "{} of {} positions with {pieces} pieces, {:.0?} so far",
            progress.solved,
            progress.total,
            start.elapsed()
        );
    })?;
    eprintln!("wrote {} in {:.0?}", file.display(), start.elapsed());
    Ok(())
}

/// Runs `query`: prints the score of each legal move in the position after `moves`, the
/// best move first.
fn query(moves: &str) -> anyhow::Result<()> {
    let position = parse_position(moves)?;
    let scores = Solver::shared().scores_by_column(&position);
    let mut moves: Vec<(Column, Score)> = Column::all()
        .filter_map(|column| Some((column, scores[column.index()]?)))
        .collect();
    // Best first; the sort keeps equal moves in the order of the columns.
    moves.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
    for (column, score) in moves {
        println!("{column}  {}", describe(score));
    }
    Ok(())
}

/// The position after `moves`, which are columns written one after the other: `4453` is
/// column 4 twice, then 5, then 3. It is an error if a move is illegal or the game is
/// over.
fn parse_position(moves: &str) -> anyhow::Result<Position> {
    let mut game = Game::new();
    for name in moves.chars() {
        let column: Column = name.to_string().parse()?;
        game.play(column)?;
    }
    ensure!(!game.is_over(), "the game is over after {moves}");
    Ok(*game.position())
}

/// A score in words.
fn describe(score: Score) -> String {
    if score == Score::DRAW {
        return "draw".to_owned();
    }
    let result = if score.is_win() { "win" } else { "loss" };
    let pieces = score.final_pieces();
    let suffix = match (pieces % 10, pieces % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{result} with the {pieces}{suffix} piece")
}

/// Runs `graded-positions`: writes `per_count` random positions for each number of
/// pieces to `output`, with the score of every move. `seed` decides which positions.
fn graded_positions(output: &Path, per_count: usize, seed: u64) -> anyhow::Result<()> {
    let cannot_write = || format!("cannot write {}", output.display());
    let solver = Solver::shared();
    let mut file = BufWriter::new(File::create(output).with_context(cannot_write)?);
    let start = Instant::now();
    let mut random = RandomPlayer::new(seed);
    // Positions with fewer pieces belong to the openings, and with more there is little
    // left to choose.
    let numbers_of_pieces = 4..=39;
    let total = numbers_of_pieces.clone().count() * per_count;
    let mut done = 0;
    for pieces in numbers_of_pieces {
        for position in grade_random_positions(solver, pieces, per_count, &mut random) {
            serde_json::to_writer(&mut file, &position).with_context(cannot_write)?;
            // Flushed, so that the file shows how far it is.
            writeln!(file)
                .and_then(|()| file.flush())
                .with_context(cannot_write)?;
            done += 1;
            eprintln!(
                "{done} of {total} positions, {:.0?} so far",
                start.elapsed()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_score_is_described_by_the_piece_that_ends_the_game() {
        for (number, words) in [
            (12, "win with the 31st piece"),
            (-11, "loss with the 32nd piece"),
            (20, "win with the 23rd piece"),
            (30, "win with the 13th piece"),
            (0, "draw"),
        ] {
            assert_eq!(describe(Score::try_from(number).unwrap()), words);
        }
    }

    #[test]
    fn only_legal_unfinished_games_can_be_queried() {
        assert_eq!(parse_position("4453").unwrap().piece_count(), 4);
        for moves in ["8", "44a", "1111111", "1212121"] {
            assert!(parse_position(moves).is_err(), "{moves}");
        }
    }
}
