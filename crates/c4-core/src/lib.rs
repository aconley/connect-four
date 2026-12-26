//! Core types and rules for Connect 4: two players take turns dropping a piece
//! into one of seven columns of six cells, and the first to have four in a line
//! (across, up or diagonally) wins.

mod bitboard;
mod column;
mod position;

pub use column::{Column, ParseColumnError};
pub use position::{IllegalMove, Outcome, Position, Side};

/// Number of rows of the board. Rows count from zero, and row 0 is the bottom
/// one.
pub const ROWS: usize = 6;
