//! Positions with the exact score of every move, to measure players with.

use std::collections::HashSet;

use c4_core::Column;
use c4_players::{Game, Player, RandomPlayer, SearchLimits};
use serde::{Deserialize, Serialize};

use crate::{Score, Solver};

/// A position and what every move in it is worth.
///
/// In JSON it is one object, such as
/// `{"moves":"4433","scores":[-2,null,3,0,0,0,0]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradedPosition {
    /// The moves that lead to the position, one digit each in JSON.
    #[serde(with = "digits")]
    pub moves: Vec<Column>,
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
/// random moves of `random` from the empty board, the game is not over in it, and no two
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
    random: &mut RandomPlayer,
) -> impl Iterator<Item = GradedPosition> {
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    while games.len() < count {
        if let Some(game) = random_game(random, pieces)
            && seen.insert(game.position().canonical().key())
        {
            games.push(game);
        }
    }
    games.into_iter().map(|game| GradedPosition {
        scores: solver.scores_by_column(game.position()),
        moves: game.moves().to_vec(),
    })
}

/// A game of `moves` random moves, or `None` if it ended on the way.
fn random_game(random: &mut RandomPlayer, moves: usize) -> Option<Game> {
    let mut game = Game::new();
    for _ in 0..moves {
        let column = random
            .choose_move(&game, &SearchLimits::default())
            .ok()
            .flatten()?;
        game.play(column).expect("random moves are legal");
    }
    Some(game).filter(|game| !game.is_over())
}

/// Moves as one string of digits, such as `"4453"`.
mod digits {
    use c4_core::Column;
    use serde::de::{Deserialize, Deserializer, Error};
    use serde::ser::Serializer;

    pub(super) fn serialize<S: Serializer>(moves: &[Column], to: S) -> Result<S::Ok, S::Error> {
        let digits: String = moves.iter().map(Column::to_string).collect();
        to.serialize_str(&digits)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Column>, D::Error> {
        String::deserialize(from)?
            .chars()
            .map(|digit| digit.to_string().parse().map_err(D::Error::custom))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use c4_core::Position;

    use super::*;

    /// The position of a graded position, which must be legal.
    fn position_of(graded: &GradedPosition) -> Position {
        *Game::from_moves(graded.moves.iter().copied())
            .unwrap()
            .position()
    }

    #[test]
    fn a_graded_position_is_one_line_of_json() {
        let json = r#"{"moves":"4433","scores":[-2,null,3,0,0,0,0]}"#;
        let graded: GradedPosition = serde_json::from_str(json).unwrap();
        assert_eq!(graded.moves.len(), 4);
        assert_eq!(graded.scores[1], None);
        assert_eq!(serde_json::to_string(&graded).unwrap(), json);
    }

    #[test]
    fn the_graded_positions_are_unfinished_unique_and_scored_at_the_legal_columns() {
        let graded = graded_positions();
        assert!(!graded.is_empty());
        let mut seen = HashSet::new();
        for graded in &graded {
            let position = position_of(graded);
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
            if graded.moves.len() >= 28 {
                let scores = solver.scores_by_column(&position_of(&graded));
                assert_eq!(graded.scores, scores, "{graded:?}");
            }
        }
    }

    #[test]
    fn the_random_player_decides_the_positions() {
        let solver = Solver::shared();
        let make = |seed| -> Vec<_> {
            let mut random = RandomPlayer::new(seed);
            grade_random_positions(solver, 30, 5, &mut random).collect()
        };
        let graded = make(1);
        assert_eq!(graded, make(1));
        assert_ne!(graded, make(2));
        assert_eq!(graded.len(), 5);
        assert!(graded.iter().all(|graded| graded.moves.len() == 30));
    }
}
