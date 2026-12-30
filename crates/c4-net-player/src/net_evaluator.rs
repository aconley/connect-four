//! Judges positions with a trained neural net.
//!
//! Microsoft's ONNX Runtime does the calculation, through the crate `ort`. The net is a file
//! that the Python code in `trainer/` wrote; `export.py` there describes what is in it.

use std::path::{Path, PathBuf};

use c4_alphazero::{Evaluator, INPUT_PLANES, Judgment, NetInput, net_input};
use c4_core::{Column, Position, Row};
use ort::environment::Environment;
use ort::session::{Session, SessionOutputs};
use ort::value::TensorRef;

/// How many probabilities the net gives for the result: of a win, a draw and a loss.
const RESULTS: usize = 3;

/// Why a net could not be loaded or run.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    /// The library is missing, or is not a version of ONNX Runtime that we can use.
    #[error("cannot load ONNX Runtime from {path}")]
    Library {
        /// The file that should be the library.
        path: PathBuf,
        /// What went wrong.
        source: ort::LoadDynamicError,
    },
    /// The file with the net is missing or broken.
    #[error("cannot load the net {path}")]
    Net {
        /// The file that should hold the net.
        path: PathBuf,
        /// What went wrong.
        source: ort::Error,
    },
    /// ONNX Runtime could not start or could not run the net, for example because the net
    /// expects another input.
    #[error("ONNX Runtime failed")]
    Runtime(#[from] ort::Error),
    /// The net has no output of this name.
    #[error("the net has no output {0:?}")]
    MissingOutput(&'static str),
    /// The output of this name does not have the right number of numbers.
    #[error("the net's output {0:?} has the wrong size")]
    WrongSize(&'static str),
    /// The output of this name holds something that is not a finite number. This happens
    /// when the training went wrong.
    #[error("the net's output {0:?} is not finite")]
    NotFinite(&'static str),
}

/// Microsoft's ONNX Runtime, loaded and ready to run nets. A process can load it only once,
/// so all of its nets share one. A clone is another handle to the same one.
#[derive(Clone, Debug)]
pub struct OnnxRuntime {
    environment: Environment,
}

impl OnnxRuntime {
    /// Loads ONNX Runtime from its shared library. The packages of `trainer/` include one, and
    /// `python -m c4_trainer.onnx_runtime` prints where it is.
    pub fn load(library: &Path) -> Result<Self, NetError> {
        // It would look for a relative path next to our program first.
        let absolute = std::path::absolute(library).unwrap_or_else(|_| library.to_owned());
        let builder = ort::init_from(absolute).map_err(|source| NetError::Library {
            path: library.to_owned(),
            source,
        })?;
        let environment = builder.with_telemetry(false).build()?;
        Ok(Self { environment })
    }
}

/// A neural net, ready to judge positions.
#[derive(Debug)]
pub struct NetEvaluator {
    session: Session,
}

impl NetEvaluator {
    /// Reads the net in the ONNX file `net`, to run it on one core of the processor.
    pub fn load(runtime: &OnnxRuntime, net: &Path) -> Result<Self, NetError> {
        let session = || -> ort::Result<Session> {
            // A game needs one position judged at a time, and that is too little work to
            // share between cores.
            Session::builder(&runtime.environment)?
                .with_intra_threads(1)?
                .commit_from_file(net)
        };
        let session = session().map_err(|source| NetError::Net {
            path: net.to_owned(),
            source,
        })?;
        Ok(Self { session })
    }
}

impl Evaluator for NetEvaluator {
    type Error = NetError;

    fn evaluate(&mut self, positions: &[Position]) -> Result<Vec<Judgment>, NetError> {
        let inputs: Vec<NetInput> = positions.iter().map(net_input).collect();
        let numbers = inputs.as_flattened().as_flattened().as_flattened();
        let shape = [positions.len(), INPUT_PLANES, Row::COUNT, Column::COUNT];
        let planes = TensorRef::from_array_view((shape, numbers))?;
        let outputs = self.session.run(ort::inputs!["planes" => planes])?;
        let policies = read_output::<{ Column::COUNT }>(&outputs, "policy", positions.len())?;
        let results = read_output::<RESULTS>(&outputs, "result", positions.len())?;
        Ok(policies
            .iter()
            .zip(results)
            .map(|(&policy_logits, [win, _, loss])| Judgment {
                policy_logits,
                value: win - loss,
            })
            .collect())
    }
}

/// Reads the output called `name`, which must hold `N` finite numbers for each position.
fn read_output<'a, const N: usize>(
    outputs: &'a SessionOutputs,
    name: &'static str,
    positions: usize,
) -> Result<&'a [[f32; N]], NetError> {
    let output = outputs.get(name).ok_or(NetError::MissingOutput(name))?;
    let (_, numbers) = output.try_extract_tensor::<f32>()?;
    let (rows, []) = numbers.as_chunks() else {
        return Err(NetError::WrongSize(name));
    };
    if rows.len() != positions {
        return Err(NetError::WrongSize(name));
    }
    if !numbers.iter().all(|number| number.is_finite()) {
        return Err(NetError::NotFinite(name));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_an_error() {
        let error = OnnxRuntime::load(Path::new("no/such/library")).unwrap_err();
        assert!(error.to_string().contains("no/such/library"), "{error}");
    }
}
