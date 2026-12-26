//! Sets of cells as the bits of a `u64`.
//!
//! The bits go up the columns, with an empty bit above each column:
//!
//! ```text
//!           1   2   3   4   5   6   7     column
//!           .   .   .   .   .   .   .
//!   top     5  12  19  26  33  40  47
//!           4  11  18  25  32  39  46
//!           3  10  17  24  31  38  45
//!           2   9  16  23  30  37  44
//!           1   8  15  22  29  36  43
//!   bottom  0   7  14  21  28  35  42
//! ```
//!
//! So `bit = 7 * column + row`. The bits above the columns (6, 13, ..., 48) are
//! never in a set. With this layout, a step in one direction is the same
//! difference between bit numbers everywhere on the board: 1 up, 7 right, 8
//! up and right, 6 down and right. That lets [`Bitboard::has_four`] test every
//! line at once with a few shifts, and [`Bitboard::fours`] collect the lines
//! that are there.

use std::ops::BitOr;

use crate::{Cell, Column, Row};

/// Bits for each column: its cells and the empty bit above them.
const STRIDE: usize = Row::COUNT + 1;

/// The differences between the bit numbers of neighbors, in each direction of a
/// line.
const UP: u32 = 1;
const RIGHT: u32 = STRIDE as u32;
const UP_RIGHT: u32 = STRIDE as u32 + 1;
const DOWN_RIGHT: u32 = STRIDE as u32 - 1;

/// A set of cells. See the module documentation for the numbering of the bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Bitboard(u64);

impl Bitboard {
    /// The set with no cells.
    pub(crate) const EMPTY: Self = Self(0);

    /// Whether the set holds `cell`.
    #[inline]
    pub(crate) const fn contains(self, cell: Cell) -> bool {
        self.0 & (1 << (STRIDE * cell.column.index() + cell.row.index())) != 0
    }

    /// Whether the set holds the top cell of `column`. If the set is all the
    /// pieces on the board, that means that the column is full.
    #[inline]
    pub(crate) const fn has_top_cell(self, column: Column) -> bool {
        let row = Row::TOP;
        self.contains(Cell { column, row })
    }

    /// The number of cells in the set.
    #[inline]
    pub(crate) const fn count(self) -> usize {
        self.0.count_ones() as usize
    }

    /// The cell where a piece dropped into `column` lands, if the cells in
    /// `occupied` are filled: the lowest cell of the column that is not. The
    /// column must not be full, and `occupied` must hold no cell above an
    /// empty one.
    #[inline]
    pub(crate) const fn landing_cell(occupied: Self, column: Column) -> Self {
        debug_assert!(!occupied.has_top_cell(column), "the column is full");
        // The filled cells of the column are a run of ones at its bottom.
        // Adding the column's lowest bit carries through the run into the
        // first zero above it. That bit is the only one that is set now and
        // was not before.
        let lowest = 1 << (STRIDE * column.index());
        Self((occupied.0 + lowest) & !occupied.0)
    }

    /// Whether the set holds four cells in a line: across, up or diagonally.
    #[inline]
    pub(crate) const fn has_four(self) -> bool {
        self.line_starts(UP) != 0
            || self.line_starts(RIGHT) != 0
            || self.line_starts(UP_RIGHT) != 0
            || self.line_starts(DOWN_RIGHT) != 0
    }

    /// The cells of the set that are part of four or more in a line.
    #[inline]
    pub(crate) fn fours(self) -> Self {
        let cells = [UP, RIGHT, UP_RIGHT, DOWN_RIGHT]
            .into_iter()
            .fold(0, |cells, d| {
                // Each start stands for itself and the three cells after it. A
                // line of five has two starts, whose fours cover all of it.
                let starts = self.line_starts(d);
                cells | starts | starts << d | starts << (2 * d) | starts << (3 * d)
            });
        Self(cells)
    }

    /// The first cell of every four in a line in one direction: the bits `n` for
    /// which the set holds `n`, `n + d`, `n + 2d` and `n + 3d`.
    ///
    /// The step `d` between neighbors picks the direction:
    ///
    /// | `d` | Direction | Example, as bits | The same cells |
    /// | --- | --- | --- | --- |
    /// | 1, [`UP`] | up a column | 0, 1, 2, 3 | column 1, from the bottom |
    /// | 7, [`RIGHT`] | along a row | 0, 7, 14, 21 | the bottom row, columns 1 to 4 |
    /// | 8, [`UP_RIGHT`] | diagonally up | 0, 8, 16, 24 | from the bottom of column 1 to column 4 |
    /// | 6, [`DOWN_RIGHT`] | diagonally down | 3, 9, 15, 21 | from column 1 to the bottom of column 4 |
    ///
    /// The other four directions would find the same lines from their other end.
    #[inline]
    const fn line_starts(self, d: u32) -> u64 {
        // Bit `n` of `pairs` says that `n` and `n + d` are both in the set.
        // Two such pairs that start `2d` apart make four in a row. For example,
        // the bottom cells of columns 1 to 4 are bits 0, 7, 14 and 21. With
        // `d` = 7, `pairs` holds 0, 7 and 14, and as it holds both 0 and 14,
        // there are four, starting at 0.
        //
        // A line cannot run off the top or bottom of the board into the next
        // column: it would have to cross one of the bits above the columns,
        // which are never set.
        let pairs = self.0 & (self.0 >> d);
        pairs & (pairs >> (2 * d))
    }

    /// The set seen from the other side: the columns in reverse order.
    #[inline]
    pub(crate) fn mirrored(self) -> Self {
        let column_bits = (1 << STRIDE) - 1;
        let mirrored = Column::all().fold(0, |mirrored, column| {
            let cells = (self.0 >> (STRIDE * column.index())) & column_bits;
            mirrored | cells << (STRIDE * column.mirrored().index())
        });
        Self(mirrored)
    }
}

impl BitOr for Bitboard {
    type Output = Self;

    #[inline]
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// The set of `cells`, with the bits as in the picture in the module
    /// documentation.
    fn board(cells: &[Cell]) -> Bitboard {
        Bitboard(cells.iter().fold(0, |bits, cell| {
            bits | 1 << (7 * cell.column.index() + cell.row.index())
        }))
    }

    /// Every line of four cells of the board, found from coordinates alone.
    fn lines() -> Vec<[Cell; 4]> {
        let mut lines = Vec::new();
        for start in Cell::all() {
            for (right, up) in [(0, 1), (1, 0), (1, 1), (1, -1)] {
                // The cell `steps` further on, or `None` if that is off the board.
                let cell = |steps: isize| {
                    let column = start.column.index().checked_add_signed(steps * right)?;
                    let row = start.row.index().checked_add_signed(steps * up)?;
                    Some(Cell {
                        column: Column::from_index(column)?,
                        row: Row::from_index(row)?,
                    })
                };
                if let [Some(a), Some(b), Some(c), Some(d)] = [0, 1, 2, 3].map(cell) {
                    lines.push([a, b, c, d]);
                }
            }
        }
        lines
    }

    #[test]
    fn every_line_is_four() {
        let lines = lines();
        assert_eq!(lines.len(), 69);
        for line in lines {
            assert!(board(&line).has_four(), "{line:?}");
        }
    }

    #[test]
    fn a_line_with_a_piece_missing_is_not_four() {
        for line in lines() {
            for missing in 0..4 {
                let mut cells = line.to_vec();
                cells.remove(missing);
                assert!(!board(&cells).has_four(), "{cells:?}");
            }
        }
    }

    #[test]
    fn contains_matches_the_numbering() {
        for cell in Cell::all() {
            let set = board(&[cell]);
            for other in Cell::all() {
                assert_eq!(set.contains(other), cell == other);
            }
        }
    }

    #[test]
    fn pieces_land_on_top_of_each_other() {
        for column in Column::all() {
            let mut occupied = Bitboard::EMPTY;
            for row in Row::all() {
                let landing = Bitboard::landing_cell(occupied, column);
                assert_eq!(landing, board(&[Cell { column, row }]));
                occupied = occupied | landing;
            }
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the column is full")]
    fn dropping_into_a_full_column_panics_in_debug_builds() {
        let column = Column::from_index(2).unwrap();
        let cells: Vec<Cell> = Row::all().map(|row| Cell { column, row }).collect();
        Bitboard::landing_cell(board(&cells), column);
    }

    /// Any set of cells of the board, as `cells[column][row]`.
    fn any_cells() -> impl Strategy<Value = [[bool; 6]; 7]> {
        any::<[[bool; 6]; 7]>()
    }

    /// Whether `grid` has `cell`.
    fn has(grid: &[[bool; 6]; 7], cell: Cell) -> bool {
        grid[cell.column.index()][cell.row.index()]
    }

    fn from_grid(grid: &[[bool; 6]; 7]) -> Bitboard {
        let cells: Vec<Cell> = Cell::all().filter(|&cell| has(grid, cell)).collect();
        board(&cells)
    }

    proptest! {
        #[test]
        fn has_four_agrees_with_checking_every_line(grid in any_cells()) {
            let expected = lines()
                .iter()
                .any(|line| line.iter().all(|&cell| has(&grid, cell)));
            prop_assert_eq!(from_grid(&grid).has_four(), expected);
        }

        #[test]
        fn fours_are_the_cells_of_every_complete_line(grid in any_cells()) {
            let expected: Vec<Cell> = lines()
                .into_iter()
                .filter(|line| line.iter().all(|&cell| has(&grid, cell)))
                .flatten()
                .collect();
            prop_assert_eq!(from_grid(&grid).fours(), board(&expected));
        }

        #[test]
        fn mirrored_reverses_the_columns(grid in any_cells()) {
            let mut reversed = grid;
            reversed.reverse();
            prop_assert_eq!(from_grid(&grid).mirrored(), from_grid(&reversed));
        }
    }
}
