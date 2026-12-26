//! The referee: plays games between Connect 4 players, checks every move, and
//! records the games.
//!
//! Every contestant is a [`Player`](c4_players::Player): an in-process one,
//! or an engine subprocess speaking the [protocol](c4_protocol), which
//! [`player_from_spec`] builds from a command-line spec. [`play_game`] plays
//! one game, and [`run_tournament`] plays a series of games between every two of
//! several players and rates them. A [`GameRecord`] serializes to the line that
//! the game log has for it.

mod rating;
mod runner;
mod spec;
mod subprocess;
mod tournament;

pub use runner::{GameRecord, Tally, Termination, play_game};
pub use spec::{SpecError, player_from_spec};
pub use tournament::{MAX_OPENING_MOVES, Standing, TournamentSettings, run_tournament};
