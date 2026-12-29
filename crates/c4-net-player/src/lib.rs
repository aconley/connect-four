//! A player that searches with a trained neural net, without Python.
//!
//! [`NetEvaluator`] runs a net that `trainer/` has written to an ONNX file, and
//! [`AlphaZeroPlayer`] searches with it for its moves.

mod net_evaluator;
mod player;

pub use net_evaluator::{NetError, NetEvaluator, OnnxRuntime};
pub use player::AlphaZeroPlayer;
