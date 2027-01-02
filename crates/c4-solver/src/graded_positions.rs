//! Positions with the exact score of every move, to measure players with.

use std::collections::HashSet;

use c4_core::Column;
use c4_players::{Game, random_game};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};

use crate::{Score, Solver};

/// A position and what every move in it is worth.
///
/// In JSON it is one object, such as
/// `{"moves":"4433","scores":[-2,null,3,0,0,0,0]}`.
#[serde_as]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradedPosition {
    /// The game that leads to the position. In JSON it is `moves`, one digit each.
    #[serde(rename = "moves")]
    #[serde_as(as = "DisplayFromStr")]
    pub game: Game,
    /// The score of each move for the side to move, column by column from the left.
    /// `None` (`null`) where the column is full.
    pub scores: [Option<Score>; Column::COUNT],
}

/// The graded positions that are part of the program.
pub fn graded_positions() -> Vec<GradedPosition> {
    include_str!("../graded_positions.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).expect("the tests read every line"))
        .collect()
}

/// Makes `count` graded positions with `pieces` pieces. Each is reached by uniformly
/// random moves, picked with `rng`, from the empty board, the game is not over in it, and no two
/// are the same or mirror images.
///
/// The positions are scored by `solver` one by one as the iterator advances. Those with
/// few pieces take long.
///
/// There must be so many different positions, or this never ends. With 4 pieces there
/// are 568, and with more there are thousands.
pub fn grade_random_positions(
    solver: &Solver,
    pieces: usize,
    count: usize,
    rng: &mut impl Rng,
) -> impl Iterator<Item = GradedPosition> {
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    while games.len() < count {
        if let Some(game) = random_game(pieces, rng)
            && !game.is_over()
            && seen.insert(game.position().canonical().key())
        {
            games.push(game);
        }
    }
    games.into_iter().map(|game| GradedPosition {
        scores: solver.scores_by_column(game.position()),
        game,
    })
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;

    #[test]
    fn a_graded_position_is_one_line_of_json() {
        let json = r#"{"moves":"4433","scores":[-2,null,3,0,0,0,0]}"#;
        let graded: GradedPosition = serde_json::from_str(json).unwrap();
        assert_eq!(graded.game.moves().len(), 4);
        assert_eq!(graded.scores[1], None);
        assert_eq!(serde_json::to_string(&graded).unwrap(), json);
    }

    #[test]
    fn the_graded_positions_are_unfinished_unique_and_scored_at_the_legal_columns() {
        let graded = graded_positions();
        assert!(!graded.is_empty());
        let mut seen = HashSet::new();
        for graded in &graded {
            let position = graded.game.position();
            assert!(!position.is_over(), "{graded:?}");
            assert!(seen.insert(position.canonical().key()), "{graded:?}");
            for column in Column::all() {
                let is_scored = graded.scores[column.index()].is_some();
                assert_eq!(is_scored, position.is_legal(column), "{graded:?}");
            }
        }
    }

    #[test]
    fn the_late_graded_positions_agree_with_the_solver() {
        let solver = Solver::shared();
        for graded in graded_positions() {
            if graded.game.moves().len() >= 28 {
                let scores = solver.scores_by_column(graded.game.position());
                assert_eq!(graded.scores, scores, "{graded:?}");
            }
        }
    }

    #[test]
    fn the_random_numbers_decide_the_positions() {
        let solver = Solver::shared();
        let make = |seed| -> Vec<_> {
            let mut rng = StdRng::seed_from_u64(seed);
            grade_random_positions(solver, 30, 5, &mut rng).collect()
        };
        let graded = make(1);
        assert_eq!(graded, make(1));
        assert_ne!(graded, make(2));
        assert_eq!(graded.len(), 5);
        assert!(graded.iter().all(|graded| graded.game.moves().len() == 30));
    }
}
