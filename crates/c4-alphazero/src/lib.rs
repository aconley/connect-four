//! The parts of an AlphaZero-style player that are the same for every neural net.
//!
//! - [`net_input`] is what a net sees of a position. Both ways to run a net need it: in
//!   Python, where it is trained, and from a finished file, without Python.
//! - [`search_positions`] looks ahead with the help of a net, or of any other
//!   [`Evaluator`]. It finds better moves than the net alone.

mod evaluator;
mod gumbel_rule;
mod net_input;
mod puct_rule;
mod tree;
mod tree_search;

pub use evaluator::{Evaluator, Judgment};
pub use net_input::{INPUT_PLANES, NetInput, net_input};
pub use tree_search::{SearchMethod, SearchResult, SearchSettings, search_positions};
