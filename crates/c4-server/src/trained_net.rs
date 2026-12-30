//! The trained neural net, which the server runs itself.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, ensure};
use c4_net_player::{NetError, NetEvaluator, OnnxRuntime};

use crate::engine::{Engine, EngineOption};

/// A net that is known to load, and the library that runs it. A clone is cheap: the weights are
/// only read when a player gets its [`evaluator`](Self::evaluator).
#[derive(Clone)]
pub struct TrainedNet {
    runtime: OnnxRuntime,
    file: PathBuf,
}

impl TrainedNet {
    /// Loads the net in the ONNX file `file`, to be run by the ONNX Runtime in `library`.
    pub fn load(file: PathBuf, library: &Path) -> Result<Self, NetError> {
        let runtime = OnnxRuntime::load(library)?;
        let net = Self { runtime, file };
        // Shows now, and not in the middle of a game, whether the net can be read.
        net.evaluator()?;
        Ok(net)
    }

    /// The net, ready to judge positions for one player.
    pub fn evaluator(&self) -> Result<NetEvaluator, NetError> {
        NetEvaluator::load(&self.runtime, &self.file)
    }

    /// The net as engines with fixed numbers of playouts, from the weakest to the strongest.
    pub fn levels(&self) -> [EngineOption; 3] {
        let level = |name: &str, playouts, description: &str| EngineOption {
            name: name.to_owned(),
            description: description.to_owned(),
            engine: Engine::Net {
                net: self.clone(),
                playouts: NonZeroU32::new(playouts).expect("a level has playouts"),
            },
        };
        [
            level(
                "pure-net",
                1,
                "A self-trained neural net. It plays the move that it likes best at first \
                 sight, without looking ahead.",
            ),
            level(
                "net-100",
                100,
                "The same neural net as pure-net, but with a short search: it looks at 100 \
                 positions before it moves.",
            ),
            level(
                "net-800",
                800,
                "The same neural net as pure-net, but with a longer search: it looks at 800 \
                 positions before it moves, usually in less than a second.",
            ),
        ]
    }
}

/// Finds the library of ONNX Runtime, by asking the Python of `trainer/` where its package
/// `onnxruntime` is. Only Python knows for sure where it installs its packages.
pub fn find_onnx_runtime() -> anyhow::Result<PathBuf> {
    let trainer = std::path::absolute("trainer")?;
    // `uv` always puts the environment here. Going through `uv run` instead could start to
    // install the packages, several GB in all.
    let output = Command::new(trainer.join(".venv/bin/python"))
        .args(["-m", "c4_trainer.onnx_runtime"])
        .current_dir(&trainer)
        .output()
        .context(
            "the Python packages of trainer/ are not installed; install them with \
             `uv sync --directory trainer`, or name the library with --onnx-runtime",
        )?;
    ensure!(
        output.status.success(),
        "Python did not find ONNX Runtime: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let path = String::from_utf8(output.stdout).context("the path is not valid UTF-8")?;
    Ok(PathBuf::from(path.trim_end()))
}
