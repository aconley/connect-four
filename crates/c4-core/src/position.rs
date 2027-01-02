//! The state of a game and the rules for moving.

use std::fmt::{self, Write};

use serde::Serialize;

use crate::bitboard::Bitboard;
use crate::{Cell, Column, Row};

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
/// lowest empty cell.
///
/// A position prints as the board, top row first, with `X` for the first side,
/// `O` for the second and the column names below.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    /// `pieces[side as usize]` holds `side`'s pieces.
    pieces: [Bitboard; 2],
    to_move: Side,
}

/// What [`Position::check_threats`] finds out about the next move, without trying any.
///
/// A threat is an empty cell that would complete four in a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreatCheck {
    /// The side to move can complete four in a line now.
    WinsNow,
    /// Whatever the side to move does, the opponent completes four with its next piece.
    LosesNext,
    /// Neither. These are the cells where a piece can land without letting the opponent
    /// win with the very next one; further ahead they may still lose. There is at least
    /// one.
    SafeMoves(Bitboard),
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

    /// The side whose piece is in `cell`, or `None` if it is empty.
    #[inline]
    pub fn piece_at(&self, cell: Cell) -> Option<Side> {
        [Side::First, Side::Second]
            .into_iter()
            .find(|&side| self.pieces[side as usize].contains(cell))
    }

    /// The cells with `side`'s pieces.
    #[inline]
    pub const fn pieces(&self, side: Side) -> Bitboard {
        self.pieces[side as usize]
    }

    /// The number of pieces on the board, which is the number of moves played.
    #[inline]
    pub fn piece_count(&self) -> usize {
        self.occupied().count()
    }

    /// The cells that a piece can land on: the lowest empty one of each column
    /// that is not full, whether or not the game is over.
    #[inline]
    fn landing_cells(&self) -> Bitboard {
        self.occupied().landing_cells()
    }

    /// The empty cells that would give `side` four in a line, whether or not a
    /// piece can land there yet.
    #[inline]
    pub fn threats(&self, side: Side) -> Bitboard {
        self.pieces(side).completing_four().without(self.occupied())
    }

    /// What the threats on the board say about the next move. Nobody may have won yet,
    /// and the board must not be full.
    ///
    /// In this order:
    ///
    /// 1. If the side to move has a threat where a piece can land now, it wins.
    /// 2. If the opponent has two such threats, only one can be blocked, so the side to
    ///    move loses.
    /// 3. If the opponent has one, the side to move has to play there.
    /// 4. It must not play directly below a threat of the opponent, who would then land
    ///    on it. If it has no other move, it loses.
    #[inline]
    pub fn check_threats(&self) -> ThreatCheck {
        let landing = self.landing_cells();
        if !(self.threats(self.to_move) & landing).is_empty() {
            return ThreatCheck::WinsNow;
        }
        let to_avoid = self.threats(self.to_move.other());
        let to_block = to_avoid & landing;
        let candidates = if to_block.is_empty() {
            landing
        } else {
            to_block
        };
        let moves = candidates.without(to_avoid.below());
        if to_block.count() > 1 || moves.is_empty() {
            ThreatCheck::LosesNext
        } else {
            ThreatCheck::SafeMoves(moves)
        }
    }

    /// A unique identifier of this position, for finding it in a table: equal positions
    /// have the same key, and different ones never do. It takes 49 bits.
    #[inline]
    pub fn key(&self) -> u64 {
        // The side to move follows from the number of pieces.
        self.pieces(self.to_move).position_key(self.occupied())
    }

    /// This position or its mirror image, whichever has the lower [`key`](Self::key).
    ///
    /// Swapping left and right changes nothing about who wins. A position and its
    /// mirror image have the same canonical position, so a table that is searched for
    /// that one needs only one entry for both.
    #[inline]
    pub fn canonical(&self) -> Self {
        let mirrored = self.mirrored();
        if mirrored.key() < self.key() {
            mirrored
        } else {
            *self
        }
    }

    /// The columns that the side to move may drop a piece into, from the left.
    /// There are none when the game is over.
    #[inline]
    pub fn legal_moves(&self) -> impl Iterator<Item = Column> + use<> {
        let occupied = self.occupied();
        let over = self.is_over();
        Column::all().filter(move |&column| !over && !occupied.has_top_cell(column))
    }

    /// The columns in which a piece wins at once for the side to move, from the left.
    /// There are none when the game is over.
    #[inline]
    pub fn winning_moves(&self) -> impl Iterator<Item = Column> + use<> {
        let wins = self.threats(self.to_move) & self.landing_cells();
        let over = self.is_over();
        wins.columns().filter(move |_| !over)
    }

    /// Whether the side to move may drop a piece into `column`.
    #[inline]
    pub fn is_legal(&self, column: Column) -> bool {
        !self.occupied().has_top_cell(column) && !self.is_over()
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
        } else if self.occupied().count() == Cell::COUNT {
            Some(Outcome::Draw)
        } else {
            None
        }
    }

    /// The cells of every line of four or more that the winner has, column by
    /// column from the left, each from the bottom up. There are none if nobody
    /// has won.
    pub fn winning_cells(&self) -> impl Iterator<Item = Cell> + use<> {
        // As in `outcome`, only the side that has just moved can have a line.
        let cells = self.pieces[self.to_move.other() as usize].fours();
        Cell::all().filter(move |&cell| cells.contains(cell))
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
        for row in Row::all().rev() {
            for column in Column::all() {
                if column.index() > 0 {
                    f.write_char(' ')?;
                }
                f.write_char(match self.piece_at(Cell { column, row }) {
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
    use std::collections::HashSet;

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
            assert!(Row::all().all(|row| start.piece_at(Cell { column, row }).is_none()));
        }
    }

    #[test]
    fn pieces_stack_and_sides_alternate() {
        let position = position("444");
        let column = column('4');
        let cells: Vec<_> = Row::all()
            .map(|row| position.piece_at(Cell { column, row }))
            .collect();
        let (x, o) = (Some(Side::First), Some(Side::Second));
        assert_eq!(cells, [x, o, x, None, None, None]);
        assert_eq!(position.to_move(), Side::Second);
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
            assert!(Row::all().all(|row| drawn.piece_at(Cell { column, row }).is_some()));
        }
        let before_the_last = position(&DRAWN_GAME[..DRAWN_GAME.len() - 1]);
        assert_eq!(before_the_last.outcome(), None);
    }

    /// The winning cells after `moves`, each as the column's name and the row.
    fn winning(moves: &str) -> Vec<(String, usize)> {
        position(moves)
            .winning_cells()
            .map(|cell| (cell.column.to_string(), cell.row.index()))
            .collect()
    }

    fn cells(cells: &[(&str, usize)]) -> Vec<(String, usize)> {
        cells
            .iter()
            .map(|&(column, row)| (column.to_owned(), row))
            .collect()
    }

    #[test]
    fn the_winning_cells_are_the_line_in_any_direction() {
        for (moves, expected) in [
            // Up, across, rising and falling.
            ("1212121", [("1", 0), ("1", 1), ("1", 2), ("1", 3)]),
            ("1122334", [("1", 0), ("2", 0), ("3", 0), ("4", 0)]),
            ("12233434474", [("1", 0), ("2", 1), ("3", 2), ("4", 3)]),
            ("76655454414", [("4", 3), ("5", 2), ("6", 1), ("7", 0)]),
        ] {
            assert_eq!(winning(moves), cells(&expected), "{moves}");
        }
    }

    #[test]
    fn a_line_of_five_wins_with_all_five_cells() {
        let five = [("1", 0), ("2", 0), ("3", 0), ("4", 0), ("5", 0)];
        assert_eq!(winning("112244553"), cells(&five));
    }

    #[test]
    fn two_lines_made_at_once_both_count() {
        // The last piece, at the bottom of column 1, completes a line across and
        // a rising one.
        let lines = [
            ("1", 0),
            ("2", 0),
            ("2", 1),
            ("3", 0),
            ("3", 2),
            ("4", 0),
            ("4", 3),
        ];
        assert_eq!(winning("2633442436471"), cells(&lines));
    }

    #[test]
    fn there_are_no_winning_cells_without_a_winner() {
        for moves in ["", "121212", DRAWN_GAME] {
            assert_eq!(winning(moves), [], "{moves:?}");
        }
    }

    /// The columns with which the side to move wins at once after `moves`.
    fn winning_moves(moves: &str) -> String {
        let columns = position(moves).winning_moves();
        columns.map(|column| column.to_string()).collect()
    }

    #[test]
    fn the_winning_moves_complete_a_line() {
        // X has three in column 1, or three in the bottom row with both ends open.
        assert_eq!(winning_moves("121212"), "1");
        assert_eq!(winning_moves("334455"), "26");
    }

    #[test]
    fn a_line_that_no_piece_can_complete_yet_is_no_winning_move() {
        // O has columns 1 to 3 of the second row, but column 4 is empty.
        assert_eq!(winning_moves("1122337"), "");
    }

    #[test]
    fn there_are_no_winning_moves_when_the_game_is_over() {
        // X has just won in column 1. O would be next, with three in column 2.
        assert!(position("1212121").is_over());
        assert_eq!(winning_moves("1212121"), "");
        assert_eq!(winning_moves(DRAWN_GAME), "");
    }

    /// The columns that `check_threats` leaves after `moves`, which must not be decided.
    fn unrefuted(moves: &str) -> String {
        match position(moves).check_threats() {
            ThreatCheck::SafeMoves(cells) => cells.columns().map(|c| c.to_string()).collect(),
            decided => panic!("{decided:?}"),
        }
    }

    #[test]
    fn without_threats_every_move_is_left() {
        assert_eq!(unrefuted(""), "1234567");
        // Column 1 is full.
        assert_eq!(unrefuted("111111"), "234567");
    }

    #[test]
    fn a_win_comes_before_everything_else() {
        // Both sides have three in a column.
        assert_eq!(position("121212").check_threats(), ThreatCheck::WinsNow);
    }

    #[test]
    fn a_single_threat_has_to_be_blocked() {
        assert_eq!(unrefuted("12121"), "1");
    }

    #[test]
    fn two_threats_at_once_cannot_be_blocked() {
        // . . O O . . .
        // . . X X X . .   O to move; X can complete the row in columns 2 and 6.
        assert_eq!(position("33445").check_threats(), ThreatCheck::LosesNext);
    }

    #[test]
    fn a_piece_must_not_go_below_a_threat_of_the_opponent() {
        // . X . . . . .
        // . O x . . . .   O to move; X would complete the diagonal at `x`, where a
        // . O . X . . .   piece can land once there is one below it.
        // . X O O X . X
        assert_eq!(unrefuted("225224437"), "124567");
    }

    #[test]
    fn no_two_positions_have_the_same_key() {
        // Every position after up to six moves.
        let mut positions = HashSet::from([Position::new()]);
        let mut all = positions.clone();
        for _ in 0..6 {
            positions = positions
                .iter()
                .flat_map(|position| position.legal_moves().map(|column| position.after(column)))
                .collect();
            all.extend(&positions);
        }
        let keys: HashSet<u64> = all.iter().map(Position::key).collect();
        assert_eq!(keys.len(), all.len());
        assert!(keys.iter().all(|&key| key < 1 << 49));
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
        fn check_threats_agrees_with_trying_the_moves(
            picks in any::<[prop::sample::Index; 42]>(),
            plies in 0..42usize,
        ) {
            let (_, position) = game(&picks[..plies]);
            prop_assume!(!position.is_over());
            let wins = |position: &Position| {
                let mut after = position.legal_moves().map(|column| position.after(column));
                after.any(|after| matches!(after.outcome(), Some(Outcome::Win(_))))
            };
            // The moves after which the opponent cannot win at once.
            let safe: Vec<Column> = position
                .legal_moves()
                .filter(|&column| !wins(&position.after(column)))
                .collect();
            match position.check_threats() {
                ThreatCheck::WinsNow => prop_assert!(wins(&position)),
                ThreatCheck::LosesNext => prop_assert!(!wins(&position) && safe.is_empty()),
                ThreatCheck::SafeMoves(cells) => {
                    prop_assert!(!wins(&position));
                    prop_assert_eq!(cells.columns().collect::<Vec<_>>(), safe);
                }
            }
        }

        #[test]
        fn mirroring_twice_changes_nothing(picks in any::<[prop::sample::Index; 42]>()) {
            let (_, position) = game(&picks);
            prop_assert_eq!(position.mirrored().mirrored(), position);
        }

        #[test]
        fn threats_are_the_empty_cells_that_would_win(
            picks in any::<[prop::sample::Index; 42]>(),
            plies in 0..30usize,
        ) {
            let (_, position) = game(&picks[..plies]);
            prop_assume!(position.outcome().is_none());
            for side in [Side::First, Side::Second] {
                for cell in Cell::all() {
                    let is_empty = position.piece_at(cell).is_none();
                    let with_cell = position.pieces(side).with(cell);
                    let wins = is_empty && with_cell.has_four();
                    prop_assert_eq!(position.threats(side).contains(cell), wins);
                }
            }
        }

        #[test]
        fn mirror_images_have_the_same_canonical_position(
            picks in any::<[prop::sample::Index; 42]>(),
        ) {
            let (_, position) = game(&picks);
            let canonical = position.canonical();
            prop_assert_eq!(position.mirrored().canonical(), canonical);
            prop_assert!(canonical == position || canonical == position.mirrored());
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
