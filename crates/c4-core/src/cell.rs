//! The rows and cells of the board.

use serde::Serialize;

use crate::Column;

/// One of the six rows, indexed from zero, from the bottom.
///
/// In JSON, a row is its index, such as `0` for the bottom one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct Row(u8);

impl Row {
    /// Number of rows.
    pub const COUNT: usize = 6;

    /// The top row.
    pub(crate) const TOP: Self = Self(Self::COUNT as u8 - 1);

    /// The row with the given zero-based index, or `None` if `index` is off the
    /// board.
    #[inline]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < Self::COUNT {
            Some(Self(index as u8))
        } else {
            None
        }
    }

    /// Index in `0..6`, from the bottom.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// All rows, bottom to top.
    #[inline]
    pub fn all() -> impl DoubleEndedIterator<Item = Self> + ExactSizeIterator {
        (0..Self::COUNT as u8).map(Self)
    }
}

/// A cell of the board.
///
/// In JSON, such as `{"column":"4","row":0}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Cell {
    /// The column that the cell is in.
    pub column: Column,
    /// The row that the cell is in.
    pub row: Row,
}

impl Cell {
    /// Number of cells.
    pub const COUNT: usize = Column::COUNT * Row::COUNT;

    /// All cells, column by column from the left, each from the bottom up.
    #[inline]
    pub fn all() -> impl Iterator<Item = Self> {
        Column::all().flat_map(|column| Row::all().map(move |row| Self { column, row }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_index_accepts_exactly_the_rows_of_the_board() {
        for index in (0..100).chain([usize::MAX]) {
            let row = Row::from_index(index);
            assert_eq!(row.map(Row::index), (index < 6).then_some(index));
        }
    }

    #[test]
    fn all_yields_every_row_from_the_bottom() {
        let indices: Vec<usize> = Row::all().map(Row::index).collect();
        assert_eq!(indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(Row::all().last(), Some(Row::TOP));
    }
}
