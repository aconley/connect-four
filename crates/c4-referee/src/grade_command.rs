//! The `grade` subcommand: what players do in positions whose every move has a known
//! score.

use std::cmp::Ordering;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use anyhow::{Context, anyhow};
use c4_core::Column;
use c4_players::{Game, Player, SearchLimits};
use c4_referee::player_from_spec;
use c4_solver::{GradedPosition, Score, graded_positions};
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
    graded.sort_by(Grades::best_first);
    print_table(
        [
            "player",
            "no mistake",
            "4 to 15",
            "16 to 27",
            "28 to 39",
            "exact",
        ],
        graded.iter().map(Grades::row),
    );
    Ok(ExitCode::SUCCESS)
}

/// Asks `player` for its move in each of the `positions`.
fn grade(
    player: &mut dyn Player,
    positions: &[(Game, GradedPosition)],
    limits: &SearchLimits,
) -> anyhow::Result<Grades> {
    let name = player.name().to_owned();
    let mut grades = Grades::new(name.clone());
    for (game, graded) in positions {
        let column = player
            .new_game()
            .and_then(|()| player.choose_move(game, limits))
            .with_context(|| name.clone())?
            .with_context(|| format!("{name} chose no move"))?;
        grades
            .add(game.moves().len(), &graded.scores, column)
            .with_context(|| format!("{name} chose the full column {column}"))?;
    }
    Ok(grades)
}

/// How many moves of one kind of position were good.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Count {
    moves: u32,
    without_mistake: u32,
    exact: u32,
}

impl Count {
    fn add(&mut self, other: Self) {
        self.moves += other.moves;
        self.without_mistake += other.without_mistake;
        self.exact += other.exact;
    }
}

/// How one player did.
#[derive(Debug)]
struct Grades {
    name: String,
    /// By the pieces on the board: up to 15, 16 to 27, and more.
    stages: [Count; 3],
}

impl Grades {
    fn new(name: String) -> Self {
        Self {
            name,
            stages: [Count::default(); 3],
        }
    }

    /// Counts the move into `column` in a position with `pieces` pieces, whose moves
    /// have these `scores`. `None` if the column is full.
    fn add(
        &mut self,
        pieces: usize,
        scores: &[Option<Score>; Column::COUNT],
        column: Column,
    ) -> Option<()> {
        let score = scores[column.index()]?;
        let best = scores.iter().flatten().copied().max()?;
        // A win, a draw or a loss, ordered as scores are.
        let result = |score: Score| score.cmp(&Score::DRAW);
        let stage = match pieces {
            ..16 => 0,
            16..28 => 1,
            _ => 2,
        };
        self.stages[stage].add(Count {
            moves: 1,
            without_mistake: u32::from(result(score) == result(best)),
            exact: u32::from(score == best),
        });
        Some(())
    }

    fn total(&self) -> Count {
        let mut total = Count::default();
        for stage in self.stages {
            total.add(stage);
        }
        total
    }

    /// Fewer mistakes first, and among equals more exact moves. All players have the
    /// same positions, so counts compare as shares do.
    fn best_first(&self, other: &Self) -> Ordering {
        let merit = |grades: &Self| (grades.total().without_mistake, grades.total().exact);
        merit(other).cmp(&merit(self))
    }

    /// The line of the table.
    fn row(&self) -> [String; 6] {
        let total = self.total();
        let share = |good: u32, moves: u32| match moves {
            0 => "-".to_owned(),
            _ => format!("{:.1}%", 100.0 * f64::from(good) / f64::from(moves)),
        };
        let sound = |count: Count| share(count.without_mistake, count.moves);
        let [early, middle, late] = self.stages;
        [
            self.name.clone(),
            sound(total),
            sound(early),
            sound(middle),
            sound(late),
            share(total.exact, total.moves),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scores of the columns, from numbers: `None` for a full one.
    fn scores(numbers: [Option<i8>; 7]) -> [Option<Score>; 7] {
        numbers.map(|number| number.map(|n| Score::try_from(n).unwrap()))
    }

    /// The count after the move into the column called `name`.
    fn judged(numbers: [Option<i8>; 7], name: &str) -> Option<Count> {
        let mut grades = Grades::new("player".to_owned());
        grades.add(30, &scores(numbers), name.parse().unwrap())?;
        Some(grades.total())
    }

    #[test]
    fn a_move_is_a_mistake_only_if_it_gives_away_a_win_or_a_draw() {
        // A quick win, a slower one, a draw, two losses, and two full columns.
        let all = [Some(5), Some(2), Some(0), Some(-2), Some(-5), None, None];
        // Without a win: a draw and a loss.
        let drawn = [Some(0), Some(-3), None, None, None, None, None];
        // Without a draw: a later and a sooner loss.
        let lost = [Some(-1), Some(-7), None, None, None, None, None];
        for (numbers, column, without_mistake, exact) in [
            (all, "1", 1, 1),
            // The win is kept, but it is slower.
            (all, "2", 1, 0),
            (all, "3", 0, 0),
            (all, "4", 0, 0),
            (drawn, "1", 1, 1),
            (drawn, "2", 0, 0),
            (lost, "1", 1, 1),
            (lost, "2", 1, 0),
        ] {
            let count = Count {
                moves: 1,
                without_mistake,
                exact,
            };
            assert_eq!(judged(numbers, column), Some(count), "{numbers:?} {column}");
        }
    }

    #[test]
    fn a_full_column_is_not_counted() {
        assert_eq!(judged([None; 7], "1"), None);
    }

    #[test]
    fn moves_are_counted_by_the_pieces_on_the_board() {
        let mut grades = Grades::new("player".to_owned());
        let numbers = scores([Some(1); 7]);
        for pieces in [4, 15, 16, 27, 28, 39, 39] {
            grades.add(pieces, &numbers, "1".parse().unwrap()).unwrap();
        }
        assert_eq!(grades.stages.map(|count| count.moves), [2, 2, 3]);
    }

    #[test]
    fn the_table_has_shares_and_a_dash_for_no_positions() {
        let mut grades = Grades::new("player".to_owned());
        let numbers = scores([Some(1), Some(0), None, None, None, None, None]);
        for name in ["1", "1", "2"] {
            grades.add(30, &numbers, name.parse().unwrap()).unwrap();
        }
        assert_eq!(
            grades.row(),
            ["player", "66.7%", "-", "-", "66.7%", "66.7%"]
        );
    }
}
