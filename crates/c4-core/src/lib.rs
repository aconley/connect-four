//! Core types and rules for Connect 4: two players take turns dropping a piece
//! into one of seven columns of six cells, and the first to have four in a line
//! (across, up or diagonally) wins.

mod bitboard;
mod cell;
mod column;
mod position;

pub use bitboard::Bitboard;
pub use cell::{Cell, Row};
pub use column::{Column, ParseColumnError};
pub use position::{IllegalMove, Outcome, Position, Side, ThreatCheck};
