//! The parts of an AlphaZero-style player that are the same for every neural net.
//!
//! So far that is [`net_input`], what a net sees of a position. Both ways to run a net
//! need it: in Python, where it is trained, and from a finished file, without Python.

mod net_input;

pub use net_input::{INPUT_PLANES, NetInput, net_input};
