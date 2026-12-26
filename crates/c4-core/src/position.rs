//! The state of a game and the rules for moving.

use std::fmt::{self, Write};

use serde::Serialize;

use crate::bitboard::Bitboard;
use crate::{Column, ROWS};

/// One of the two players: `first` or `second` in JSON and other data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// The player who moves first.
    First = 0,
    /// The player who moves second.
    Second = 1,
}

impl Side {
    /// The opponent of this side.
    #[inline]
    pub const fn other(self) -> Self {
        match self {
            Self::First => Self::Second,
            Self::Second => Self::First,
        }
    }
}

/// The result of a finished game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// The side that made four in a line.
    Win(Side),
    /// The board filled up first.
    Draw,
}

/// The error from playing a move that the rules do not allow: the column is
/// full, or the game is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("illegal move: {0}")]
pub struct IllegalMove(pub Column);

/// The pieces on the board and whose turn it is.
///
/// A move is the [`Column`] that a piece is dropped into. The piece lands on the
/// lowest empty cell. Rows count from zero, and row 0 is the bottom one.
///
/// A position prints as the board, top row first, with `X` for the first side,
/// `O` for the second and the column names below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// `pieces[side as usize]` holds `side`'s pieces.
    pieces: [Bitboard; 2],
    to_move: Side,
}

impl Position {
    /// The empty board at the start of a game.
    pub const fn new() -> Self {
        Self {
            pieces: [Bitboard::EMPTY; 2],
            to_move: Side::First,
        }
    }

    /// The side whose turn it is. In a finished game, this is the side that
    /// would have moved next.
    #[inline]
    pub const fn to_move(&self) -> Side {
        self.to_move
    }

    /// The side whose piece is in `column` and `row`, or `None` if the cell is
    /// empty or `row` is off the board.
    #[inline]
    pub fn piece_at(&self, column: Column, row: usize) -> Option<Side> {
        if row >= ROWS {
            return None;
        }
        [Side::First, Side::Second]
            .into_iter()
            .find(|&side| self.pieces[side as usize].contains(column, row))
    }

    /// The columns that the side to move may drop a piece into, from the left.
    /// There are none when the game is over.
    #[inline]
    pub fn legal_moves(&self) -> impl Iterator<Item = Column> + use<> {
        let occupied = self.occupied();
        let over = self.is_over();
        Column::all().filter(move |&column| !over && !occupied.contains(column, ROWS - 1))
    }

    /// Whether the side to move may drop a piece into `column`.
    #[inline]
    pub fn is_legal(&self, column: Column) -> bool {
        !self.occupied().contains(column, ROWS - 1) && !self.is_over()
    }

    /// Drops a piece into `column` and hands the turn to the other side. An
    /// illegal move leaves the position unchanged.
    #[inline]
    pub fn play(&mut self, column: Column) -> Result<(), IllegalMove> {
        if !self.is_legal(column) {
            return Err(IllegalMove(column));
        }
        *self = self.after(column);
        Ok(())
    }

    /// The position after dropping a piece into `column`, which must be legal.
    /// This is for callers such as search that only play moves taken from
    /// [`legal_moves`](Self::legal_moves) and cannot afford the check. An
    /// illegal move is not memory-unsafe, but leaves a position the rules could
    /// never reach, so later answers about it are meaningless. Debug builds
    /// check legality and panic on an illegal move.
    #[inline]
    #[must_use]
    pub fn after(&self, column: Column) -> Self {
        debug_assert!(self.is_legal(column), "illegal move: {column}");
        let mut after = *self;
        let landing = Bitboard::landing_cell(self.occupied(), column);
        after.pieces[self.to_move as usize] = self.pieces[self.to_move as usize] | landing;
        after.to_move = self.to_move.other();
        after
    }

    /// The result, or `None` while the game is still going.
    #[inline]
    pub fn outcome(&self) -> Option<Outcome> {
        // Only the side that has just moved can have made four: the game ends
        // as soon as one does.
        let last = self.to_move.other();
        if self.pieces[last as usize].has_four() {
            Some(Outcome::Win(last))
        } else if self.occupied().count() == Column::COUNT * ROWS {
            Some(Outcome::Draw)
        } else {
            None
        }
    }

    /// Whether the game is over: a side has four, or the board is full.
    #[inline]
    pub fn is_over(&self) -> bool {
        self.outcome().is_some()
    }

    /// The position seen from the other side of the board: the columns in
    /// reverse order. It has the same value, and its best moves are the
    /// mirrored ones.
    #[inline]
    #[must_use]
    pub fn mirrored(&self) -> Self {
        Self {
            pieces: self.pieces.map(Bitboard::mirrored),
            to_move: self.to_move,
        }
    }

    /// The cells that hold a piece.
    #[inline]
    fn occupied(&self) -> Bitboard {
        self.pieces[0] | self.pieces[1]
    }
}

impl Default for Position {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for row in (0..ROWS).rev() {
            for column in Column::all() {
                if column.index() > 0 {
                    f.write_char(' ')?;
                }
                f.write_char(match self.piece_at(column, row) {
                    Some(Side::First) => 'X',
                    Some(Side::Second) => 'O',
                    None => '.',
                })?;
            }
            f.write_char('\n')?;
        }
        for column in Column::all() {
            if column.index() > 0 {
                f.write_char(' ')?;
            }
            write!(f, "{column}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// A full game that nobody wins, found by random play.
    const DRAWN_GAME: &str = "547125662261271266215743771576315353334444";

    fn column(name: char) -> Column {
        name.to_string().parse().unwrap()
    }

    /// The position after the moves in `names`, one digit each.
    fn position(names: &str) -> Position {
        let mut position = Position::new();
        for name in names.chars() {
            position.play(column(name)).unwrap();
        }
        position
    }

    fn legal(position: &Position) -> String {
        position.legal_moves().map(|c| c.to_string()).collect()
    }

    #[test]
    fn a_new_game_is_empty_and_every_column_is_legal() {
        let start = Position::new();
        assert_eq!(start, Position::default());
        assert_eq!(start.to_move(), Side::First);
        assert_eq!(start.outcome(), None);
        assert_eq!(legal(&start), "1234567");
        for column in Column::all() {
            assert!((0..ROWS).all(|row| start.piece_at(column, row).is_none()));
        }
    }

    #[test]
    fn pieces_stack_and_sides_alternate() {
        let position = position("444");
        let cells: Vec<_> = (0..ROWS)
            .map(|row| position.piece_at(column('4'), row))
            .collect();
        let (x, o) = (Some(Side::First), Some(Side::Second));
        assert_eq!(cells, [x, o, x, None, None, None]);
        assert_eq!(position.to_move(), Side::Second);
    }

    #[test]
    fn there_is_no_piece_above_the_board() {
        let position = position("111111");
        for row in [ROWS, ROWS + 1, usize::MAX] {
            assert_eq!(position.piece_at(column('1'), row), None);
        }
    }

    #[test]
    fn a_full_column_is_illegal_and_changes_nothing() {
        let mut full = position("111111");
        let before = full;
        assert_eq!(legal(&full), "234567");
        assert!(!full.is_legal(column('1')));
        assert_eq!(full.play(column('1')), Err(IllegalMove(column('1'))));
        assert_eq!(full, before);
    }

    #[test]
    fn four_in_a_line_wins_for_the_side_that_made_it() {
        for (moves, winner) in [
            // Up, across, and both diagonals.
            ("1212121", Side::First),
            ("1122334", Side::First),
            ("12233434474", Side::First),
            ("76655454414", Side::First),
            ("71213141", Side::Second),
        ] {
            assert_eq!(position(moves).outcome(), Some(Outcome::Win(winner)));
            let before_the_last = position(&moves[..moves.len() - 1]);
            assert_eq!(before_the_last.outcome(), None, "{moves}");
        }
    }

    #[test]
    fn nothing_is_legal_after_a_win() {
        let mut won = position("1212121");
        assert!(won.is_over());
        assert_eq!(legal(&won), "");
        for column in Column::all() {
            assert!(!won.is_legal(column));
            assert_eq!(won.play(column), Err(IllegalMove(column)));
        }
    }

    #[test]
    fn a_full_board_without_four_is_a_draw() {
        let drawn = position(DRAWN_GAME);
        assert_eq!(drawn.outcome(), Some(Outcome::Draw));
        assert_eq!(legal(&drawn), "");
        for column in Column::all() {
            assert!((0..ROWS).all(|row| drawn.piece_at(column, row).is_some()));
        }
        let before_the_last = position(&DRAWN_GAME[..DRAWN_GAME.len() - 1]);
        assert_eq!(before_the_last.outcome(), None);
    }

    #[test]
    fn printing_shows_the_top_row_first() {
        assert_eq!(
            position("4453").to_string(),
            ". . . . . . .\n\
             . . . . . . .\n\
             . . . . . . .\n\
             . . . . . . .\n\
             . . . O . . .\n\
             . . O X X . .\n\
             1 2 3 4 5 6 7"
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "illegal move")]
    fn after_panics_on_illegal_moves_in_debug_builds() {
        let _ = position("1212121").after(column('3'));
    }

    #[test]
    fn an_illegal_move_names_its_column() {
        assert_eq!(IllegalMove(column('4')).to_string(), "illegal move: 4");
    }

    /// The positions of a game in which each move is picked by an entry of
    /// `picks`, until the game ends or the picks run out. Returns the moves too.
    fn game(picks: &[prop::sample::Index]) -> (Vec<Column>, Position) {
        let mut position = Position::new();
        let mut moves = Vec::new();
        for pick in picks {
            let legal: Vec<Column> = position.legal_moves().collect();
            if legal.is_empty() {
                break;
            }
            let column = legal[pick.index(legal.len())];
            position = position.after(column);
            moves.push(column);
        }
        (moves, position)
    }

    proptest! {
        #[test]
        fn mirroring_twice_changes_nothing(picks in any::<[prop::sample::Index; 42]>()) {
            let (_, position) = game(&picks);
            prop_assert_eq!(position.mirrored().mirrored(), position);
        }

        #[test]
        fn playing_mirrored_moves_gives_the_mirrored_position(
            picks in any::<[prop::sample::Index; 42]>(),
        ) {
            let (moves, position) = game(&picks);
            let mut mirrored = Position::new();
            for column in moves {
                mirrored.play(column.mirrored()).unwrap();
            }
            prop_assert_eq!(mirrored, position.mirrored());
            prop_assert_eq!(mirrored.outcome(), position.outcome());
        }
    }
}
