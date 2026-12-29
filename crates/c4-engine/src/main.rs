//! `c4-engine`: speaks the Connect 4 protocol on stdin and stdout.

use std::io::{self, BufWriter};
use std::num::NonZeroU32;
use std::path::PathBuf;

use c4_built_in::BuiltInPlayer;
use c4_net_player::{AlphaZeroPlayer, NetError, NetEvaluator, OnnxRuntime};
use c4_players::Player;
use clap::{Args, Parser};

/// Speaks the Connect 4 protocol on stdin and stdout.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The player that chooses moves, unless `--net` is given.
    #[arg(long, value_enum, default_value_t = BuiltInPlayer::Greedy)]
    player: BuiltInPlayer,

    /// Seed for the player's random choices. With `--net` there are none.
    #[arg(long, default_value_t = 0)]
    seed: u64,

    #[command(flatten)]
    net: Option<NetOptions>,

    // Not one of the `NetOptions`, because its default value would count as asking for a net.
    /// How many positions to look at with the net for each move, if there is time. A limit on the
    /// depth has no effect, so a high number needs a time limit.
    #[arg(long, value_name = "N", default_value = "800", requires = "net")]
    simulations: NonZeroU32,
}

/// What it takes to play with a neural net: all of it, or none.
#[derive(Args)]
#[group(requires_all = ["net", "onnx_runtime"])]
struct NetOptions {
    /// Play with this neural net, an ONNX file from `python -m c4_trainer.export`.
    #[arg(long, value_name = "FILE", required = false, conflicts_with_all = ["player", "seed"])]
    net: PathBuf,

    /// The library that runs the net. In `trainer/`, `python -m c4_trainer.onnx_runtime`
    /// prints where it is.
    #[arg(long, value_name = "FILE", required = false)]
    onnx_runtime: PathBuf,
}

impl NetOptions {
    fn build_player(
        &self,
        simulations: NonZeroU32,
    ) -> Result<AlphaZeroPlayer<NetEvaluator>, NetError> {
        let runtime = OnnxRuntime::load(&self.onnx_runtime)?;
        let evaluator = NetEvaluator::load(&runtime, &self.net)?;
        Ok(AlphaZeroPlayer::new(evaluator, simulations))
    }
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut player: Box<dyn Player> = match cli.net {
        Some(options) => Box::new(options.build_player(cli.simulations)?),
        None => cli.player.build(cli.seed),
    };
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

    /// Reads a command line with `arguments`.
    fn parse(arguments: &str) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(
            ["c4-engine"]
                .into_iter()
                .chain(arguments.split_whitespace()),
        )
    }

    #[test]
    fn the_command_line_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn without_a_net_there_are_no_net_options() {
        for arguments in ["", "--player hard --seed 3"] {
            assert!(parse(arguments).unwrap().net.is_none(), "{arguments}");
        }
    }

    #[test]
    fn a_net_needs_a_library_and_replaces_the_player() {
        let cli = parse("--net a.onnx --onnx-runtime b.so").unwrap();
        assert!(cli.net.is_some());
        assert_eq!(cli.simulations.get(), 800);
        for arguments in [
            "--net a.onnx",
            "--onnx-runtime b.so",
            "--simulations 100",
            "--net a.onnx --onnx-runtime b.so --player hard",
            "--net a.onnx --onnx-runtime b.so --simulations 0",
        ] {
            assert!(parse(arguments).is_err(), "{arguments}");
        }
    }
}
