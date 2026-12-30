//! The parts of an AlphaZero-style player that are the same for every neural net.
//!
//! - [`net_input`] is what a net sees of a position. Both ways to run a net need it: in
//!   Python, where it is trained, and from a finished file, without Python.
//! - [`search_positions`] looks ahead with the help of a net, or of any other
//!   [`Evaluator`]. It finds better moves than the net alone.
//! - [`GameSearch`] does the same for one player's moves in a game, and keeps what is still of
//!   use from one move to the next. It also finds out which results are certain.
//! - [`play_against_itself`] plays games with that search, for a net to learn from.

mod evaluator;
mod game_search;
mod gumbel_rule;
mod net_input;
mod proven_result;
mod puct_rule;
mod self_play;
mod tree;
mod tree_search;

pub use evaluator::{Evaluator, Judgment};
pub use game_search::{FoundMove, GameSearch};
pub use net_input::{INPUT_PLANES, NetInput, net_input};
pub use self_play::{GameResult, SelfPlayExample, SelfPlaySettings, play_against_itself};
pub use tree_search::{SearchMethod, SearchResult, SearchSettings, search_positions};
