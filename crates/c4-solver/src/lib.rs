//! Finds the exact result of a Connect 4 position under perfect play.
//!
//! A [`Solver`] searches one position at a time to the end of the game, and answers with
//! a [`Score`]: who wins, and how soon. The search itself is explained in the
//! documentation of the private module `solver`.
//!
//! [`PerfectPlayer`] plays with these scores, [`generate_openings`] works out the
//! scores of the first moves in advance, and [`graded_positions`] are positions with
//! known scores to measure players with. [`MoveGrades`] counts how well one did.

mod graded_positions;
mod move_grades;
mod openings;
mod perfect_player;
mod score;
mod solver;
mod transposition_table;

pub use graded_positions::{GradedPosition, grade_random_positions, graded_positions};
pub use move_grades::{FullColumn, MoveCounts, MoveGrades};
pub use openings::{OpeningsError, OpeningsProgress, generate_openings};
pub use perfect_player::PerfectPlayer;
pub use score::{Score, ScoreOutOfRange};
pub use solver::{MoveScore, Solver};
