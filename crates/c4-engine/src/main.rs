//! `c4-engine`: speaks the Connect 4 protocol on stdin and stdout.

use std::io::{self, BufWriter};

use c4_built_in::BuiltInPlayer;
use clap::Parser;

/// Speaks the Connect 4 protocol on stdin and stdout.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The player that chooses moves.
    #[arg(long, value_enum, default_value_t = BuiltInPlayer::Greedy)]
    player: BuiltInPlayer,

    /// Seed for the player's random choices.
    #[arg(long, default_value_t = 0)]
    seed: u64,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut player = cli.player.build(cli.seed);
    c4_engine::run(
        &mut *player,
        io::stdin().lock(),
        BufWriter::new(io::stdout().lock()),
    )?;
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
}
