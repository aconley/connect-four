//! The `tournament` subcommand.

use std::collections::HashSet;
use std::process::ExitCode;

use c4_referee::{Standing, player_from_spec, run_tournament};
use clap::Args;

use crate::cli::{GameLog, SeriesOptions, describe_spec, print_table};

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

    #[command(flatten)]
    series: SeriesOptions,
}

/// Runs the command. Succeeds with exit status 1 if a player failed.
pub fn run(args: TournamentArgs) -> Result<ExitCode, String> {
    let options = &args.series;
    let mut players = Vec::new();
    for (spec, index) in args.players.iter().zip(0..) {
        let seed = options.seed.wrapping_add(index);
        players.push(player_from_spec(spec, seed, options.timeout())?);
    }
    // The table and the log tell players apart by name.
    let mut names = HashSet::new();
    if let Some(player) = players.iter().find(|player| !names.insert(player.name())) {
        return Err(format!(
            "{} is listed twice; a built-in player can be listed again with another seed",
            player.name()
        ));
    }
    let mut log = GameLog::create(options)?;
    let mut standings = run_tournament(
        &mut players,
        args.games,
        options.game.rules(),
        &options.game.limits(),
        |record| log.add(record),
    );
    standings.sort_by(|a, b| b.elo.total_cmp(&a.elo));
    print_standings(&standings);
    log.finish()
}

fn print_standings(standings: &[Standing]) {
    print_table(
        [
            "player",
            "Elo",
            "wins",
            "draws",
            "losses",
            "mistakes",
            "points lost/move",
        ],
        standings.iter().map(|Standing { tally, elo, grade }| {
            [
                tally.name.clone(),
                format!("{elo:+.0}"),
                tally.wins.to_string(),
                tally.draws.to_string(),
                tally.losses.to_string(),
                format!("{:.1}%", 100.0 * grade.mistake_rate()),
                format!("{:.3}", grade.points_lost_per_placement()),
            ]
        }),
    );
}
