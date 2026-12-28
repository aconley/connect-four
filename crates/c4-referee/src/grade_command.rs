//! The `grade` subcommand: what players do in positions whose every move has a known
//! score.

use std::cmp::Ordering;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use anyhow::{Context, anyhow};
use c4_players::{Game, Player, SearchLimits};
use c4_referee::player_from_spec;
use c4_solver::{GradedPosition, MoveGrades, graded_positions};
use clap::Args;

use crate::cli::{
    DEFAULT_MOVE_TIME, DEFAULT_TIMEOUT_SECS, GameOptions, describe_spec, print_table,
};

/// The options of `grade`.
#[derive(Args)]
pub struct GradeArgs {
    #[arg(
        value_name = "SPEC",
        required = true,
        help = describe_spec("The players")
    )]
    players: Vec<String>,

    #[command(flatten)]
    game: GameOptions,

    /// Slack for subprocess replies, in seconds, as in `tournament`.
    #[arg(long, value_name = "T", default_value_t = DEFAULT_TIMEOUT_SECS)]
    timeout_secs: u64,

    /// The base seed for built-in players without their own: the first gets S, the
    /// second S+1, and so on.
    #[arg(long, value_name = "S", default_value_t = 0)]
    seed: u64,
}

/// Grades the players: asks each for its move in every graded position, and prints a
/// table of how often they made no mistake, the best player first. The players run at
/// the same time, as many as there are cores.
pub fn run(args: GradeArgs) -> anyhow::Result<ExitCode> {
    let positions = graded_positions()
        .into_iter()
        .map(|graded| {
            let game = Game::from_moves(graded.moves.iter().copied())
                .context("a graded position has an illegal move")?;
            Ok((game, graded))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let limits = args.game.limits(DEFAULT_MOVE_TIME);
    let timeout = Duration::from_secs(args.timeout_secs);
    let players: Vec<(&String, u64)> = args
        .players
        .iter()
        .enumerate()
        .map(|(index, spec)| (spec, args.seed.wrapping_add(index as u64)))
        .collect();

    let cores = thread::available_parallelism().map_or(1, usize::from);
    let mut graded = Vec::new();
    for batch in players.chunks(cores) {
        // A player cannot move between threads, so each thread builds its own.
        let results = thread::scope(|scope| {
            let threads: Vec<_> = batch
                .iter()
                .map(|&(spec, seed)| {
                    let positions = &positions;
                    let thread = scope.spawn(move || {
                        let mut player =
                            player_from_spec(spec, seed, timeout).with_context(|| spec.clone())?;
                        grade(player.as_mut(), positions, &limits)
                    });
                    (spec, thread)
                })
                .collect();
            threads
                .into_iter()
                .map(|(spec, thread)| thread.join().map_err(|_| anyhow!("{spec} crashed"))?)
                .collect::<anyhow::Result<Vec<_>>>()
        })?;
        graded.extend(results);
    }
    graded.sort_by(PlayerGrades::best_first);
    let [early, middle, late] = MoveGrades::STAGES;
    print_table(
        ["player", "no mistake", early, middle, late, "exact"],
        graded.iter().map(PlayerGrades::row),
    );
    Ok(ExitCode::SUCCESS)
}

/// Asks `player` for its move in each of the `positions`.
fn grade(
    player: &mut dyn Player,
    positions: &[(Game, GradedPosition)],
    limits: &SearchLimits,
) -> anyhow::Result<PlayerGrades> {
    let name = player.name().to_owned();
    let mut moves = MoveGrades::default();
    for (game, graded) in positions {
        let chosen = player
            .new_game()
            .and_then(|()| player.choose_move(game, limits))
            .with_context(|| name.clone())?;
        moves
            .add(graded, chosen.column)
            .with_context(|| format!("{name} chose an illegal move"))?;
    }
    Ok(PlayerGrades { name, moves })
}

/// How one player did.
#[derive(Debug)]
struct PlayerGrades {
    name: String,
    moves: MoveGrades,
}

impl PlayerGrades {
    /// Fewer mistakes first, and among equals more exact moves. All players have the
    /// same positions, so counts compare as shares do.
    fn best_first(&self, other: &Self) -> Ordering {
        let merit = |grades: &Self| {
            let total = grades.moves.total();
            (total.without_mistake, total.exact)
        };
        merit(other).cmp(&merit(self))
    }

    /// The line of the table.
    fn row(&self) -> [String; 6] {
        let percent = |share: f64| format!("{:.1}%", 100.0 * share);
        let total = self.moves.total();
        let [early, middle, late] = self
            .moves
            .by_stage()
            .map(|counts| percent(counts.share_without_mistake()));
        [
            self.name.clone(),
            percent(total.share_without_mistake()),
            early,
            middle,
            late,
            percent(total.share_exact()),
        ]
    }
}
