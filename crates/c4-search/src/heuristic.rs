//! Estimates the [`Value`] of a position without looking ahead, for positions where
//! the search stops before it knows who wins.
//!
//! # Odd and even threats
//!
//! A threat is an empty cell that would complete four in a line. Most threats
//! cannot be used at once, because the cell below is still empty, and neither side
//! wants to be the one to fill it. So the rest of the board fills up first, until
//! someone has to play below the threat.
//!
//! Who that is depends on the row, counted from 1 at the bottom. Say that column 1 is
//! the last one left, and empty. The other six columns hold 36 pieces, an even
//! number, so it is the first player's turn. The first player gets row 1, the second
//! row 2, and so on: the first player gets the odd rows and the second the even
//! ones. So a threat of the first player on an odd row usually wins in the end, and
//! so does one of the second player on an even row. Other threats at best keep the
//! opponent out of a cell.
//!
//! In each column only the lowest threat counts here, whoever has it. The game is
//! likely to end there, or the cell to be blocked, before a higher one matters.

use c4_core::{Bitboard, Cell, Column, Position, Row, Side};

use crate::value::Value;

/// Estimates how good a position is, without looking ahead.
///
/// The search uses it where it stops before the result is certain. A bad heuristic
/// makes the search play worse, but cannot make it wrong about a proven result.
pub(crate) trait Heuristic {
    /// The value of `position` for the side to move. It must be an estimate or a
    /// draw, and the same for the mirror image.
    fn estimate(&self, position: &Position) -> Value;
}

/// A [`Heuristic`] that counts threats, as the [module documentation](self)
/// explains, and adds a little for pieces in cells that are part of many lines.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThreatsAndLines;

// The weights are rounded from a least-squares fit to the exact results of about
// 4,000 positions with 12 to 29 pieces, and then compared in tournaments. Only their
// ratios matter.

/// The value of a threat in a row that its owner is likely to get.
const THREAT_IN_OWN_ROW: i16 = 30;

/// The value of a threat in any other row.
const THREAT_IN_OTHER_ROW: i16 = 10;

/// The value of a piece for each of the board's 69 lines that its cell is part of.
const LINE: i16 = 2;

impl Heuristic for ThreatsAndLines {
    #[inline]
    fn estimate(&self, position: &Position) -> Value {
        let [first, second] = [Side::First, Side::Second].map(|side| position.threats(side));
        let lowest = (first | second).lowest_in_columns();
        let threats = |threats: Bitboard, in_own_row: Bitboard| {
            let threats = threats & lowest;
            let own = (threats & in_own_row).count() as i16;
            let other = threats.count() as i16 - own;
            THREAT_IN_OWN_ROW * own + THREAT_IN_OTHER_ROW * other
        };
        let odd = Bitboard::ODD_ROWS;
        let for_first = threats(first, odd) - threats(second, lowest.without(odd))
            + LINE * (lines(position.pieces(Side::First)) - lines(position.pieces(Side::Second)));
        Value::bounded_estimate(match position.to_move() {
            Side::First => for_first,
            Side::Second => -for_first,
        })
    }
}

/// How many of the board's lines each cell is part of, bottom row first. The upper
/// three rows mirror the lower three.
const LINES_THROUGH: [[u8; Column::COUNT]; Row::COUNT] = [
    [3, 4, 5, 7, 5, 4, 3],
    [4, 6, 8, 10, 8, 6, 4],
    [5, 8, 11, 13, 11, 8, 5],
    [5, 8, 11, 13, 11, 8, 5],
    [4, 6, 8, 10, 8, 6, 4],
    [3, 4, 5, 7, 5, 4, 3],
];

/// [`LINES_THROUGH`] by binary digit: `LINES_DIGITS[i]` has the cells for which the
/// number has digit `i`, which is worth `2^i`. For example, a corner has 3 lines,
/// which is 11 in binary, so it is in sets 0 and 1.
const LINES_DIGITS: [Bitboard; 4] = {
    let mut digits = [Bitboard::EMPTY; 4];
    let mut index = 0;
    // `for` is not allowed in constants.
    while index < Cell::COUNT {
        let column = Column::from_index(index % Column::COUNT).unwrap();
        let row = Row::from_index(index / Column::COUNT).unwrap();
        let mut digit = 0;
        while digit < digits.len() {
            if LINES_THROUGH[row.index()][column.index()] >> digit & 1 == 1 {
                digits[digit] = digits[digit].with(Cell { column, row });
            }
            digit += 1;
        }
        index += 1;
    }
    digits
};

/// The sum of [`LINES_THROUGH`] over `cells`.
#[inline]
fn lines(cells: Bitboard) -> i16 {
    // Counting the cells that have a digit takes one step for all of them, so this
    // takes four steps however many cells there are.
    let digits = LINES_DIGITS.into_iter().enumerate();
    digits
        .map(|(i, digit)| ((cells & digit).count() as i16) << i)
        .sum()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::test_positions::{any_position, position};

    /// The estimate for the first player.
    fn for_first(position: &Position) -> Value {
        let value = ThreatsAndLines.estimate(position);
        match position.to_move() {
            Side::First => value,
            Side::Second => -value,
        }
    }

    #[test]
    fn the_table_of_lines_is_right() {
        for cell in Cell::all() {
            // Count the lines that have the cell as their first, second, third or fourth.
            let (c, r) = (cell.column.index() as i32, cell.row.index() as i32);
            let mut count = 0;
            for (dc, dr) in [(0, 1), (1, 0), (1, 1), (1, -1)] {
                for steps_back in 0..4 {
                    let on_board = (0..4).all(|i| {
                        let steps = i - steps_back;
                        (0..7).contains(&(c + steps * dc)) && (0..6).contains(&(r + steps * dr))
                    });
                    count += u8::from(on_board);
                }
            }
            assert_eq!(LINES_THROUGH[cell.row.index()][cell.column.index()], count);
        }
    }

    /// Checks that the position after `moves` looks like `drawing`, and that its threats
    /// are worth `expected` to the first player.
    ///
    /// The drawing leaves out empty rows at the top. In empty cells, `x` marks a threat
    /// of X, `o` one of O, and `*` one of both. X moves first, and is likely to get the
    /// 1st, 3rd and 5th row from the bottom, and O the others.
    #[track_caller]
    fn check_threats(moves: &str, drawing: [&str; 4], expected: i16) {
        let position = position(moves);
        let [first, second] = [Side::First, Side::Second].map(|side| position.threats(side));
        let symbol = |cell| match position.piece_at(cell) {
            Some(Side::First) => "X",
            Some(Side::Second) => "O",
            None => match (first.contains(cell), second.contains(cell)) {
                (true, true) => "*",
                (true, false) => "x",
                (false, true) => "o",
                (false, false) => ".",
            },
        };
        let rows: Vec<String> = Row::all()
            .rev()
            .map(|row| {
                let symbols: Vec<_> = Column::all()
                    .map(|column| symbol(Cell { column, row }))
                    .collect();
                symbols.join(" ")
            })
            .collect();
        let (top, bottom) = rows.split_at(2);
        assert_eq!(top, [". . . . . . ."; 2]);
        assert_eq!(bottom, drawing);

        let [first, second] = [Side::First, Side::Second].map(|side| position.pieces(side));
        let for_lines = LINE * (lines(first) - lines(second));
        assert_eq!(
            for_first(&position),
            Value::bounded_estimate(expected + for_lines)
        );
    }

    #[test]
    fn an_empty_board_is_even() {
        assert_eq!(ThreatsAndLines.estimate(&Position::new()), Value::DRAW);
    }

    #[test]
    fn a_piece_is_worth_two_for_each_line_through_its_cell() {
        // X in the middle of the bottom row, which is part of 7 lines.
        let one = position("4");
        assert_eq!(for_first(&one), Value::bounded_estimate(14));
        // It is O's turn, for whom that is bad.
        let for_second = ThreatsAndLines.estimate(&one);
        assert_eq!(for_second, Value::bounded_estimate(-14));
        // O in the corner, which is part of 3 lines, takes off 6.
        let two = position("41");
        assert_eq!(for_first(&two), Value::bounded_estimate(8));
    }

    #[test]
    fn a_threat_of_x_counts_more_in_an_odd_row() {
        check_threats(
            "2252244",
            [
                ". X . . . . .",
                ". O x . . . .",
                ". O . X . . .",
                ". X . O X . .",
            ],
            THREAT_IN_OWN_ROW,
        );
        check_threats(
            "3536536",
            [
                ". . . . . . .",
                ". . O . . . .",
                ". . X x X X .",
                ". . X . O O .",
            ],
            THREAT_IN_OTHER_ROW,
        );
    }

    #[test]
    fn a_threat_of_o_counts_more_in_an_even_row() {
        check_threats(
            "576655",
            [
                ". . . o . . .",
                ". . . . O . .",
                ". . . . X O .",
                ". . . . X X O",
            ],
            -THREAT_IN_OWN_ROW,
        );
        check_threats(
            "57757734",
            [
                ". . . . . . O",
                ". . . . . o X",
                ". . . . O . X",
                ". . X O X . O",
            ],
            -THREAT_IN_OTHER_ROW,
        );
    }

    #[test]
    fn only_the_lower_of_two_threats_in_a_column_counts() {
        check_threats(
            "766444417",
            [
                ". . . X . . .",
                ". . . O x . .",
                ". . . X x X X",
                "O . . O . O X",
            ],
            THREAT_IN_OTHER_ROW,
        );
    }

    #[test]
    fn a_threat_above_one_of_the_opponent_does_not_count() {
        check_threats(
            "132331122",
            [
                ". . . . . . .",
                "X X X x . . .",
                "O O O o . . .",
                "X X O . . . .",
            ],
            -THREAT_IN_OWN_ROW,
        );
    }

    #[test]
    fn a_cell_that_both_sides_want_counts_for_both() {
        check_threats(
            "455255442",
            [
                ". . . . O . .",
                ". . . O X . .",
                ". X * X X . .",
                ". O . X O . .",
            ],
            THREAT_IN_OTHER_ROW - THREAT_IN_OWN_ROW,
        );
    }

    #[test]
    fn threats_in_different_columns_add_up() {
        check_threats(
            "53424334",
            [
                ". x . . o . .",
                ". . X O . . .",
                ". . O X . . .",
                ". O O X X . .",
            ],
            THREAT_IN_OTHER_ROW - THREAT_IN_OWN_ROW,
        );
    }

    proptest! {
        #[test]
        fn lines_adds_up_the_table(position in any_position()) {
            let pieces = position.pieces(Side::First);
            let expected: u8 = Cell::all()
                .filter(|&cell| pieces.contains(cell))
                .map(|cell| LINES_THROUGH[cell.row.index()][cell.column.index()])
                .sum();
            prop_assert_eq!(lines(pieces), i16::from(expected));
        }

        #[test]
        fn mirror_images_have_the_same_estimate(position in any_position()) {
            prop_assert_eq!(
                ThreatsAndLines.estimate(&position),
                ThreatsAndLines.estimate(&position.mirrored())
            );
        }
    }
}
