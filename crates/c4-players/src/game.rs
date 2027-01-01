use std::fmt;
use std::str::FromStr;

use c4_core::{Column, IllegalMove, Outcome, ParseColumnError, Position};

/// A game in progress: the moves played so far and the current position.
///
/// Every move is checked for legality as it is played. The position before
/// each move is kept on a stack, so [`undo`](Game::undo) is a pop rather than
/// a replay. A [`Position`] is a few words, and a game has at most 42 moves,
/// so the stack costs almost nothing.
///
/// As text, a game is its moves, one digit each: `4453` is column 4 twice, then 5, then 3.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    moves: Vec<Column>,
    /// `positions_before_moves[i]` is the position before `moves[i]`.
    positions_before_moves: Vec<Position>,
    position: Position,
}

impl Game {
    /// Starts a game with no moves played.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a game and plays `moves` in order. Returns the error for the
    /// first illegal move, if any.
    pub fn from_moves(moves: impl IntoIterator<Item = Column>) -> Result<Self, IllegalMove> {
        let mut game = Self::new();
        for column in moves {
            game.play(column)?;
        }
        Ok(game)
    }

    /// The current position.
    pub fn position(&self) -> &Position {
        &self.position
    }

    /// The moves played so far, oldest first.
    pub fn moves(&self) -> &[Column] {
        &self.moves
    }

    /// Drops a piece into `column` for the side to move, or returns an error and
    /// leaves the game unchanged if that is illegal.
    pub fn play(&mut self, column: Column) -> Result<(), IllegalMove> {
        let before = self.position;
        self.position.play(column)?;
        self.positions_before_moves.push(before);
        self.moves.push(column);
        Ok(())
    }

    /// Takes back the last move and returns it, or returns `None` at the
    /// start of the game.
    pub fn undo(&mut self) -> Option<Column> {
        let column = self.moves.pop()?;
        self.position = self
            .positions_before_moves
            .pop()
            .expect("one position per move");
        Some(column)
    }

    /// Whether a side has four, or the board is full.
    pub fn is_over(&self) -> bool {
        self.position.is_over()
    }

    /// The result, or `None` while the game is still going.
    pub fn outcome(&self) -> Option<Outcome> {
        self.position.outcome()
    }
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.moves.iter().try_for_each(|column| column.fmt(f))
    }
}

/// The error from parsing text that is no [`Game`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ParseGameError {
    /// A character is not a column.
    #[error(transparent)]
    Column(#[from] ParseColumnError),
    /// A move is not legal.
    #[error(transparent)]
    IllegalMove(#[from] IllegalMove),
}

impl FromStr for Game {
    type Err = ParseGameError;

    fn from_str(moves: &str) -> Result<Self, ParseGameError> {
        let mut game = Self::new();
        for column in moves.chars() {
            game.play(column.to_string().parse()?)?;
        }
        Ok(game)
    }
}

#[cfg(test)]
mod tests {
    use c4_core::Side;

    use super::*;

    fn columns(names: &str) -> Vec<Column> {
        names
            .chars()
            .map(|name| name.to_string().parse().unwrap())
            .collect()
    }

    #[test]
    fn a_new_game_is_empty() {
        let game = Game::new();
        assert_eq!(*game.position(), Position::new());
        assert!(game.moves().is_empty());
        assert_eq!(game.outcome(), None);
    }

    #[test]
    fn moves_are_recorded_in_order() {
        let game = Game::from_moves(columns("45")).unwrap();
        assert_eq!(game.moves(), columns("45"));
        assert_eq!(game.position().to_move(), Side::First);
    }

    #[test]
    fn an_illegal_move_is_rejected_and_changes_nothing() {
        let mut game = Game::from_moves(columns("111111")).unwrap();
        let before = *game.position();
        let one = columns("1")[0];
        assert_eq!(game.play(one), Err(IllegalMove(one)));
        assert_eq!(game.moves(), columns("111111"));
        assert_eq!(*game.position(), before);
    }

    #[test]
    fn undo_restores_each_earlier_position_exactly() {
        let moves = columns("4453");
        let mut game = Game::new();
        let mut snapshots = vec![*game.position()];
        for &column in &moves {
            game.play(column).unwrap();
            snapshots.push(*game.position());
        }
        for (i, expected) in snapshots.iter().enumerate().rev().skip(1) {
            assert_eq!(game.undo(), Some(moves[i]));
            assert_eq!(game.position(), expected);
            assert_eq!(game.moves(), &moves[..i]);
        }
        assert_eq!(game.undo(), None);
    }

    #[test]
    fn from_moves_rejects_illegal_input() {
        let bad = Game::from_moves(columns("12121213"));
        assert_eq!(bad.unwrap_err(), IllegalMove(columns("3")[0]));
    }

    #[test]
    fn the_outcome_appears_when_the_game_ends_and_goes_on_undo() {
        let mut game = Game::from_moves(columns("121212")).unwrap();
        assert!(!game.is_over());
        assert_eq!(game.outcome(), None);
        game.play(columns("1")[0]).unwrap();
        assert!(game.is_over());
        assert_eq!(game.outcome(), Some(Outcome::Win(Side::First)));
        assert!(game.undo().is_some());
        assert_eq!(game.outcome(), None);
    }

    #[test]
    fn a_game_is_written_as_its_moves_and_read_back() {
        let game: Game = "4453".parse().unwrap();
        assert_eq!(game.moves(), columns("4453"));
        assert_eq!(game.to_string(), "4453");
        assert_eq!("".parse(), Ok(Game::new()));
    }

    #[test]
    fn text_with_another_character_is_no_game() {
        let error = "44a".parse::<Game>().unwrap_err();
        assert_eq!(error.to_string(), "invalid column \"a\": expected 1 to 7");
    }

    #[test]
    fn text_with_an_illegal_move_is_no_game() {
        // The column is full, or the game is over.
        for moves in ["1111111", "12121213"] {
            let error = moves.parse::<Game>().unwrap_err();
            assert!(matches!(error, ParseGameError::IllegalMove(_)), "{moves}");
        }
    }
}
