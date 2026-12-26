//! Positions for the tests of the other crates, which have this one as a
//! `dev-dependency`. It is not part of any program.

use c4_core::{Cell, Column, Position};
use proptest::prelude::*;
use proptest::sample::Index;

/// The position after `moves`, one digit each.
pub fn position(moves: &str) -> Position {
    let mut position = Position::new();
    for name in moves.chars() {
        position.play(name.to_string().parse().unwrap()).unwrap();
    }
    position
}

/// A position after any number of random moves in which the game is not over.
pub fn any_position() -> impl Strategy<Value = Position> {
    position_with(0..Cell::COUNT)
}

/// A position after a random number of random moves, one of `pieces`, in which the
/// game is not over.
pub fn position_with(pieces: std::ops::Range<usize>) -> impl Strategy<Value = Position> {
    (any::<[Index; Cell::COUNT]>(), pieces).prop_map(|(picks, pieces)| {
        let mut position = Position::new();
        for pick in &picks[..pieces] {
            // Leave out the moves that end the game.
            let going_on: Vec<Column> = position
                .legal_moves()
                .filter(|&column| position.after(column).outcome().is_none())
                .collect();
            if going_on.is_empty() {
                break;
            }
            position = position.after(going_on[pick.index(going_on.len())]);
        }
        position
    })
}
