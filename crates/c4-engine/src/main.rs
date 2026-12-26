//! `c4-engine`: speaks the Connect 4 protocol on stdin and stdout.

use std::io::{self, BufWriter};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::LazyLock;

use c4_az::{AlphaZeroPlayer, Device, EvaluatorError, NetEvaluator, OnnxRuntime};
use c4_built_in::BuiltInPlayer;
use c4_players::Player;
use clap::{Parser, ValueEnum, builder::PossibleValue};

/// Speaks the Connect 4 text protocol on stdin and stdout.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The player that chooses moves.
    #[arg(long, value_enum, default_value_t = PlayerKind::BuiltIn(BuiltInPlayer::Greedy))]
    player: PlayerKind,

    /// Seed for the player's random choices. `alphazero` makes none.
    #[arg(long, default_value_t = 0)]
    seed: u64,

    /// The neural net of `alphazero`: an ONNX file from the training in `trainer/`.
    #[arg(long, value_name = "FILE", required_if_eq("player", "alphazero"))]
    net: Option<PathBuf>,

    /// The library that runs the net of `alphazero`. `python -m c4_trainer.onnx_runtime`
    /// in `trainer/` prints where it is.
    #[arg(long, value_name = "FILE", required_if_eq("player", "alphazero"))]
    onnx_runtime: Option<PathBuf>,

    /// How many positions `alphazero` looks at for each move, if there is time.
    #[arg(long, default_value = "800")]
    simulations: NonZeroU32,
}

/// The players this engine can run.
#[derive(Clone, Copy)]
enum PlayerKind {
    BuiltIn(BuiltInPlayer),
    AlphaZero,
}

// Written by hand, because the derived one can't take in the names of the built-in
// players.
impl ValueEnum for PlayerKind {
    fn value_variants<'a>() -> &'a [Self] {
        static KINDS: LazyLock<Vec<PlayerKind>> = LazyLock::new(|| {
            let built_in = BuiltInPlayer::all().iter().copied();
            built_in
                .map(PlayerKind::BuiltIn)
                .chain([PlayerKind::AlphaZero])
                .collect()
        });
        &KINDS
    }

    fn to_possible_value(&self) -> Option<PossibleValue> {
        match self {
            Self::BuiltIn(player) => player.to_possible_value(),
            Self::AlphaZero => Some(PossibleValue::new("alphazero").help(
                "Searches with a neural net that learned by playing against itself. \
                 Needs `--net` and `--onnx-runtime`",
            )),
        }
    }
}

impl Cli {
    fn build_player(&self) -> Result<Box<dyn Player>, String> {
        let has_net_options = self.net.is_some() || self.onnx_runtime.is_some();
        if has_net_options && !matches!(self.player, PlayerKind::AlphaZero) {
            return Err("--net and --onnx-runtime need --player alphazero".to_owned());
        }
        Ok(match self.player {
            PlayerKind::BuiltIn(player) => player.build(self.seed),
            PlayerKind::AlphaZero => {
                let (Some(net), Some(library)) = (&self.net, &self.onnx_runtime) else {
                    unreachable!("clap requires both options for this player");
                };
                let player = alpha_zero(net, library, self.simulations);
                Box::new(player.map_err(|error| error.to_string())?)
            }
        })
    }
}

fn alpha_zero(
    net: &Path,
    library: &Path,
    simulations: NonZeroU32,
) -> Result<AlphaZeroPlayer<NetEvaluator>, EvaluatorError> {
    let runtime = OnnxRuntime::load(library)?;
    let evaluator = NetEvaluator::load(&runtime, net, Device::Cpu)?;
    let topology = evaluator.topology();
    Ok(AlphaZeroPlayer::new(evaluator, topology, simulations))
}

fn main() -> ExitCode {
    let result = Cli::parse().build_player().and_then(|mut player| {
        c4_engine::run(
            &mut *player,
            io::stdin().lock(),
            BufWriter::new(io::stdout().lock()),
        )
        .map_err(|error| error.to_string())
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("c4-engine: {message}");
            ExitCode::FAILURE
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

    #[test]
    fn a_net_goes_with_alphazero_only() {
        assert!(Cli::try_parse_from(["c4-engine", "--player", "hard"]).is_ok());
        let alphazero = ["c4-engine", "--player", "alphazero"];
        assert!(Cli::try_parse_from(alphazero).is_err());
        let with_net = ["--net", "a.onnx", "--onnx-runtime", "library"];
        assert!(Cli::try_parse_from(alphazero.into_iter().chain(with_net)).is_ok());
        let other_player = ["c4-engine", "--player", "hard"];
        let cli = Cli::try_parse_from(other_player.into_iter().chain(with_net)).unwrap();
        assert!(cli.build_player().is_err());
    }
}
