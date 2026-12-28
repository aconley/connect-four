//! Finds moves by looking ahead: alpha-beta search, with a heuristic that
//! estimates the positions where it stops.
//!
//! [`AlphaBetaPlayer`] plays with this search, as far ahead as its [`Lookahead`]
//! allows. The search itself is explained in the documentation of the private module
//! `search`.

mod heuristic;
mod player;
mod search;
mod transposition_table;
mod value;

pub use player::{AlphaBetaPlayer, Lookahead};
