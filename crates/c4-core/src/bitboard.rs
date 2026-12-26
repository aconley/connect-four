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
//! that are there. [`Bitboard::completing_four`] finds the cells that a line
//! still lacks in the same way.

use std::ops::{BitAnd, BitOr};

use crate::{Cell, Column, Row};

/// Bits for each column: its cells and the empty bit above them.
const STRIDE: usize = Row::COUNT + 1;

/// The differences between the bit numbers of neighbors, in each direction of a
/// line.
const UP: u32 = 1;
const RIGHT: u32 = STRIDE as u32;
const UP_RIGHT: u32 = STRIDE as u32 + 1;
const DOWN_RIGHT: u32 = STRIDE as u32 - 1;

/// The bottom cell of every column.
const BOTTOM_ROW: u64 = {
    let mut bits = 0;
    let mut column = 0;
    // `for` is not allowed in constants.
    while column < Column::COUNT {
        bits |= 1 << (STRIDE * column);
        column += 1;
    }
    bits
};

/// Every cell of the board: six ones from each bit of the bottom row.
const BOARD: u64 = BOTTOM_ROW * ((1 << Row::COUNT) - 1);

/// A set of cells.
///
/// It is a `u64` with one bit for each cell, so combining two sets with `&` or `|`
/// takes one instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bitboard(u64);

impl Bitboard {
    /// The set with no cells.
    pub const EMPTY: Self = Self(0);

    /// The cells of the rows that players call odd: the 1st, 3rd and 5th from the
    /// bottom, whose [`Row::index`] is 0, 2 and 4.
    pub const ODD_ROWS: Self = Self(BOTTOM_ROW | BOTTOM_ROW << 2 | BOTTOM_ROW << 4);

    /// Whether the set holds `cell`.
    #[inline]
    pub const fn contains(self, cell: Cell) -> bool {
        self.0 & (1 << (STRIDE * cell.column.index() + cell.row.index())) != 0
    }

    /// The set with `cell` added.
    #[inline]
    #[must_use]
    pub const fn with(self, cell: Cell) -> Self {
        Self(self.0 | 1 << (STRIDE * cell.column.index() + cell.row.index()))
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
    pub const fn count(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Whether the set has no cells.
    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The cells of this set that are not in `other`.
    #[inline]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The cells directly below those of this set. A cell of the bottom row has
    /// none below it.
    #[inline]
    pub(crate) const fn below(self) -> Self {
        // The bottom cell of a column moves to the empty bit above the column
        // before it, or out of the number, so it has to be removed.
        Self((self.0 >> UP) & BOARD)
    }

    /// The columns that have a cell in the set, from the left.
    #[inline]
    pub fn columns(self) -> impl Iterator<Item = Column> {
        let column_bits = (1 << STRIDE) - 1;
        Column::all().filter(move |column| (self.0 >> (STRIDE * column.index())) & column_bits != 0)
    }

    /// The lowest cell of the set in each column that has one.
    #[inline]
    pub const fn lowest_in_columns(self) -> Self {
        // For a single number, `n & !(n - 1)` is its lowest one: subtracting 1 clears
        // that bit, sets those below it and leaves those above it. Subtracting the
        // bottom row does this in every column at once. The bits above the columns are
        // set first, so that an empty column doesn't borrow from the next.
        let guarded = self.0 | BOTTOM_ROW << Row::COUNT;
        Self(self.0 & !(guarded - BOTTOM_ROW))
    }

    /// The lowest cell of each column that is not in the set, where there is one.
    /// The set must hold no cell above one that it lacks, like all the pieces on
    /// a board.
    #[inline]
    pub(crate) const fn landing_cells(self) -> Self {
        // As in `landing_cell`, for all the columns at once. In a full column the
        // carry ends in the empty bit above it, which is not part of the board.
        Self((self.0 + BOTTOM_ROW) & BOARD)
    }

    /// The cells that are not in the set and would complete a four in a line with
    /// three that are.
    #[inline]
    pub(crate) const fn completing_four(self) -> Self {
        Self(
            self.line_gaps(UP)
                | self.line_gaps(RIGHT)
                | self.line_gaps(UP_RIGHT)
                | self.line_gaps(DOWN_RIGHT),
        )
    }

    /// A unique identifier of a position: the same position always has the same one,
    /// and no other position has it. This set must be the pieces of the side to move,
    /// and `occupied` the pieces of both sides.
    #[inline]
    pub(crate) const fn position_key(self, occupied: Self) -> u64 {
        // Each column gets a 1 just above its pieces, zeros above that, and below it
        // a 1 for each piece of this set and a 0 for each of the other side. For
        // example, a column with this side's piece at the bottom and two of the other
        // side's on it becomes 0001001, from the top. The highest 1 tells how many
        // pieces there are, and the bits below it whose they are.
        ((occupied.0 + BOTTOM_ROW) & !occupied.0) | self.0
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

    /// The cells that would complete a four in a line in one direction: the bits `n`
    /// that are not in the set, although the other three of a line are. The step `d`
    /// picks the direction, as in [`line_starts`](Self::line_starts).
    #[inline]
    const fn line_gaps(self, d: u32) -> u64 {
        let set = self.0;
        // Bit `n` of `two_before` says that `n - d` and `n - 2d` are both in the set,
        // and bit `n` of `two_after` that `n + d` and `n + 2d` are.
        let two_before = (set << d) & (set << (2 * d));
        let two_after = (set >> d) & (set >> (2 * d));
        // The gap can be in four places, here `_` in a line of `x`.
        let gaps = two_before & (set << (3 * d)) // x x x _
            | two_before & (set >> d) // x x _ x
            | two_after & (set << d) // x _ x x
            | two_after & (set >> (3 * d)); // _ x x x
        // The bits above the columns can come up here, but are not cells.
        gaps & BOARD & !set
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

impl BitAnd for Bitboard {
    type Output = Self;

    #[inline]
    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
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

    /// The set of the cells marked `x` in `drawing`, which has the top row first.
    fn drawn(drawing: [&str; 6]) -> Bitboard {
        let mut set = Bitboard::EMPTY;
        for (row, line) in Row::all().rev().zip(drawing) {
            let symbols: Vec<&str> = line.split(' ').collect();
            assert_eq!(symbols.len(), Column::COUNT, "{line}");
            for (column, symbol) in Column::all().zip(symbols) {
                if symbol == "x" {
                    set = set.with(Cell { column, row });
                }
            }
        }
        set
    }

    #[test]
    fn a_line_can_be_completed_at_its_ends_or_in_a_gap() {
        let set = drawn([
            ". . . . . . .",
            ". . . . . . .",
            "x . x x . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . x x x . .",
        ]);
        let expected = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". x . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". x . . . x .",
        ]);
        assert_eq!(set.completing_four(), expected);
    }

    #[test]
    fn a_column_and_a_rising_diagonal_can_be_completed() {
        let set = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". . . x . . .",
            ". . . . . . x",
            ". x . . . . x",
            "x . . . . . x",
        ]);
        let expected = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . x",
            ". . x . . . .",
            ". . . . . . .",
            ". . . . . . .",
        ]);
        assert_eq!(set.completing_four(), expected);
    }

    #[test]
    fn a_falling_diagonal_can_be_completed() {
        let set = drawn([
            ". . . . . . .",
            ". . . . . . .",
            "x . . . . . .",
            ". . . . . . .",
            ". . x . . . .",
            ". . . x . . .",
        ]);
        let expected = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". x . . . . .",
            ". . . . . . .",
            ". . . . . . .",
        ]);
        assert_eq!(set.completing_four(), expected);
    }

    #[test]
    fn three_that_reach_the_edge_cannot_be_completed_past_it() {
        let set = drawn([
            "x . . . . . .",
            "x . . . . . .",
            "x . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            "x x x . . . .",
        ]);
        let expected = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            "x . . . . . .",
            ". . . . . . .",
            ". . . x . . .",
        ]);
        assert_eq!(set.completing_four(), expected);
    }

    #[test]
    fn cells_in_two_columns_are_not_a_line_up() {
        // Their bits are 4, 5, 7 and 8, and bit 6 is the empty one above column 1.
        let set = drawn([
            "x . . . . . .",
            "x . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". x . . . . .",
            ". x . . . . .",
        ]);
        let expected = drawn([
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
        ]);
        assert_eq!(set.completing_four(), expected);
    }

    #[test]
    fn nothing_lies_below_the_bottom_row() {
        let set = drawn([
            "x . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . . x . . .",
            ". . . . . . .",
            "x . x . . . x",
        ]);
        let expected = drawn([
            ". . . . . . .",
            "x . . . . . .",
            ". . . . . . .",
            ". . . . . . .",
            ". . . x . . .",
            ". . . . . . .",
        ]);
        assert_eq!(set.below(), expected);
    }

    #[test]
    fn the_lowest_cell_is_found_next_to_full_and_empty_columns() {
        let set = drawn([
            ". x . . x . x",
            ". x . . . . .",
            ". x . x x . .",
            ". x . . . . .",
            ". x . x . . .",
            ". x . . . . .",
        ]);
        let expected = drawn([
            ". . . . . . x",
            ". . . . . . .",
            ". . . . x . .",
            ". . . . . . .",
            ". . . x . . .",
            ". x . . . . .",
        ]);
        assert_eq!(set.lowest_in_columns(), expected);
    }

    #[test]
    fn an_empty_board_has_the_bottom_row_to_land_on_and_a_full_one_nothing() {
        let bottom: Vec<Cell> = Cell::all().filter(|cell| cell.row.index() == 0).collect();
        assert_eq!(Bitboard::EMPTY.landing_cells(), board(&bottom));
        let all: Vec<Cell> = Cell::all().collect();
        assert_eq!(board(&all).landing_cells(), Bitboard::EMPTY);
    }

    #[test]
    fn position_keys_tell_owners_and_heights_apart() {
        let column = Column::from_index(2).unwrap();
        let cell = |row| Cell {
            column,
            row: Row::from_index(row).unwrap(),
        };
        let occupied = board(&[cell(0), cell(1), cell(2)]);
        // This side has the bottom piece and the other side the two above, as in the
        // example in `position_key`. The column starts at bit 14.
        let key = board(&[cell(0)]).position_key(occupied);
        assert_eq!((key >> 14) & 0b111_1111, 0b000_1001);
        // The key changes with the owner of a piece, and with the height even if the
        // pieces of this side stay the same.
        assert_ne!(board(&[cell(1)]).position_key(occupied), key);
        assert_ne!(
            board(&[cell(0)]).position_key(board(&[cell(0), cell(1)])),
            key
        );
    }

    #[test]
    fn landing_cells_are_those_of_the_columns_that_are_not_full() {
        // Column 1 is empty, 2 holds one piece, and so on up to 7, which is full.
        let height = |column: Column| column.index();
        let filled: Vec<Cell> = Cell::all()
            .filter(|cell| cell.row.index() < height(cell.column))
            .collect();
        let expected: Vec<Cell> = Cell::all()
            .filter(|cell| cell.row.index() == height(cell.column))
            .collect();
        assert_eq!(expected.len(), 6);
        assert_eq!(board(&filled).landing_cells(), board(&expected));
    }

    #[test]
    fn with_adds_a_cell_once() {
        for cell in Cell::all() {
            let set = Bitboard::EMPTY.with(cell);
            assert_eq!(set, board(&[cell]));
            assert_eq!(set.with(cell), set);
        }
    }

    #[test]
    fn odd_rows_are_the_first_third_and_fifth() {
        for cell in Cell::all() {
            let odd = [0, 2, 4].contains(&cell.row.index());
            assert_eq!(Bitboard::ODD_ROWS.contains(cell), odd);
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
        fn completing_four_finds_what_a_line_lacks(grid in any_cells()) {
            let missing = |line: [Cell; 4]| {
                let mut missing = line.into_iter().filter(|&cell| !has(&grid, cell));
                let first = missing.next()?;
                missing.next().is_none().then_some(first)
            };
            let expected: Vec<Cell> = lines().into_iter().filter_map(missing).collect();
            prop_assert_eq!(from_grid(&grid).completing_four(), board(&expected));
        }

        #[test]
        fn below_moves_every_cell_down(grid in any_cells()) {
            let shifted = grid.map(|column| std::array::from_fn(|r| r < 5 && column[r + 1]));
            prop_assert_eq!(from_grid(&grid).below(), from_grid(&shifted));
        }

        #[test]
        fn lowest_in_columns_keeps_one_cell_of_each(grid in any_cells()) {
            let lowest = grid.map(|column| {
                let first = column.iter().position(|&is_set| is_set);
                std::array::from_fn(|r| Some(r) == first)
            });
            prop_assert_eq!(from_grid(&grid).lowest_in_columns(), from_grid(&lowest));
        }

        #[test]
        fn columns_are_those_with_a_cell(grid in any_cells()) {
            let columns: Vec<usize> = from_grid(&grid).columns().map(Column::index).collect();
            let expected: Vec<usize> = (0..7).filter(|&c| grid[c].contains(&true)).collect();
            prop_assert_eq!(columns, expected);
        }

        #[test]
        fn mirrored_reverses_the_columns(grid in any_cells()) {
            let mut reversed = grid;
            reversed.reverse();
            prop_assert_eq!(from_grid(&grid).mirrored(), from_grid(&reversed));
        }
    }
}
