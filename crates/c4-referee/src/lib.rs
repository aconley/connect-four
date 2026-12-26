//! The referee: plays matches between Connect 4 players, checks every
//! move, and logs the games.
//!
//! Every contestant is a [`Player`](c4_players::Player): an in-process one,
//! or an engine subprocess speaking the [protocol](c4_protocol), which
//! [`player_from_spec`] builds from a command-line spec. [`play_game`] plays
//! one game and [`run_series`] plays several with alternating sides.
//! [`run_tournament`] plays a series between every two of several players, rates
//! them, and grades their moves against perfect play.
//! [`GameRecord::to_json_line`] writes a finished game as one line of JSON
//! Lines and [`GameRecord::from_json_line`] reads it back.

mod grade;
mod log;
mod rating;
mod runner;
mod spec;
mod subprocess;
mod tournament;

pub use grade::Grade;
pub use log::LogParseError;
pub use runner::{GameRecord, Tally, Termination, play_game, run_series};
pub use spec::player_from_spec;
pub use tournament::{Standing, run_tournament};
