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
//! line at once with a few shifts.

use std::ops::BitOr;

use crate::{Column, ROWS};

/// Bits for each column: its cells and the empty bit above them.
const STRIDE: usize = ROWS + 1;

/// A set of cells. See the module documentation for the numbering of the bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Bitboard(u64);

impl Bitboard {
    /// The set with no cells.
    pub(crate) const EMPTY: Self = Self(0);

    /// Whether the set holds the cell in `column` and `row`, where `row` is
    /// less than [`ROWS`](crate::ROWS).
    #[inline]
    pub(crate) const fn contains(self, column: Column, row: usize) -> bool {
        debug_assert!(row < ROWS);
        self.0 & (1 << (STRIDE * column.index() + row)) != 0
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
        debug_assert!(!occupied.contains(column, ROWS - 1), "the column is full");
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
        // The differences between the bit numbers of neighbors: up, right, up
        // and right, down and right.
        self.has_four_apart(1)
            || self.has_four_apart(STRIDE as u32)
            || self.has_four_apart(STRIDE as u32 + 1)
            || self.has_four_apart(STRIDE as u32 - 1)
    }

    /// Whether the set holds bits `n`, `n + d`, `n + 2d` and `n + 3d` for some
    /// `n`.
    #[inline]
    const fn has_four_apart(self, d: u32) -> bool {
        // Bit `n` of `pairs` says that `n` and `n + d` are both in the set.
        // Two such pairs that start `2d` apart make four in a row. For example,
        // the bottom cells of columns 1 to 4 are bits 0, 7, 14 and 21. With
        // `d` = 7, `pairs` holds 0, 7 and 14, and as it holds both 0 and 14,
        // there are four.
        //
        // A line cannot run off the top or bottom of the board into the next
        // column: it would have to cross one of the bits above the columns,
        // which are never set.
        let pairs = self.0 & (self.0 >> d);
        pairs & (pairs >> (2 * d)) != 0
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

    /// A cell as zero-based column and row.
    type Cell = (usize, usize);

    fn column(index: usize) -> Column {
        Column::from_index(index).unwrap()
    }

    /// The set of `cells`, with the bits as in the picture in the module
    /// documentation.
    fn board(cells: &[Cell]) -> Bitboard {
        Bitboard(
            cells
                .iter()
                .fold(0, |bits, &(c, r)| bits | 1 << (7 * c + r)),
        )
    }

    /// Every line of four cells of the board, found from coordinates alone.
    fn lines() -> Vec<[Cell; 4]> {
        let mut lines = Vec::new();
        for c in 0..7_i32 {
            for r in 0..6_i32 {
                for (dc, dr) in [(0, 1), (1, 0), (1, 1), (1, -1)] {
                    let line = [0, 1, 2, 3].map(|i| (c + i * dc, r + i * dr));
                    let on_board =
                        |&(c, r): &(i32, i32)| (0..7).contains(&c) && (0..6).contains(&r);
                    if line.iter().all(on_board) {
                        lines.push(line.map(|(c, r)| (c as usize, r as usize)));
                    }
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
        for c in 0..7 {
            for r in 0..6 {
                let set = board(&[(c, r)]);
                for other_c in 0..7 {
                    for other_r in 0..6 {
                        let same = (c, r) == (other_c, other_r);
                        assert_eq!(set.contains(column(other_c), other_r), same);
                    }
                }
            }
        }
    }

    #[test]
    fn pieces_land_on_top_of_each_other() {
        for c in 0..7 {
            let mut occupied = Bitboard::EMPTY;
            for r in 0..6 {
                let landing = Bitboard::landing_cell(occupied, column(c));
                assert_eq!(landing, board(&[(c, r)]));
                occupied = occupied | landing;
            }
        }
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "the column is full")]
    fn dropping_into_a_full_column_panics_in_debug_builds() {
        let full = board(&[(2, 0), (2, 1), (2, 2), (2, 3), (2, 4), (2, 5)]);
        Bitboard::landing_cell(full, column(2));
    }

    /// Any set of cells of the board, as `cells[column][row]`.
    fn any_cells() -> impl Strategy<Value = [[bool; 6]; 7]> {
        any::<[[bool; 6]; 7]>()
    }

    fn from_grid(grid: &[[bool; 6]; 7]) -> Bitboard {
        let cells: Vec<Cell> = (0..7)
            .flat_map(|c| (0..6).map(move |r| (c, r)))
            .filter(|&(c, r)| grid[c][r])
            .collect();
        board(&cells)
    }

    proptest! {
        #[test]
        fn has_four_agrees_with_checking_every_line(grid in any_cells()) {
            let expected = lines()
                .iter()
                .any(|line| line.iter().all(|&(c, r)| grid[c][r]));
            prop_assert_eq!(from_grid(&grid).has_four(), expected);
        }

        #[test]
        fn mirrored_reverses_the_columns(grid in any_cells()) {
            let mut reversed = grid;
            reversed.reverse();
            prop_assert_eq!(from_grid(&grid).mirrored(), from_grid(&reversed));
        }
    }
}
