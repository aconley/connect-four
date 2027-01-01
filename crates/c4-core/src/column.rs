//! A column of the board and its `1`..`7` notation.

use std::fmt::{self, Write};
use std::str::FromStr;

use serde_with::{DeserializeFromStr, SerializeDisplay};

/// One of the seven columns, which is also what a move is.
///
/// Columns are indexed from zero, from the left, but written `1` to `7`: the
/// column with index 0 is `1`.
///
/// In JSON and other data, a column is its name, such as `"4"`.
#[derive(
    Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, SerializeDisplay, DeserializeFromStr,
)]
pub struct Column(u8);

impl Column {
    /// Number of columns.
    pub const COUNT: usize = 7;

    /// The column with the given zero-based index, or `None` if `index` is off
    /// the board.
    #[inline]
    pub const fn from_index(index: usize) -> Option<Self> {
        if index < Self::COUNT {
            Some(Self(index as u8))
        } else {
            None
        }
    }

    /// Index in `0..7`, from the left.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// All columns, left to right.
    #[inline]
    pub fn all() -> impl DoubleEndedIterator<Item = Self> + ExactSizeIterator {
        (0..Self::COUNT as u8).map(Self)
    }

    /// How many columns away the middle one is: 0 for `4`, and 3 for `1` and `7`.
    #[inline]
    pub const fn distance_from_center(self) -> usize {
        self.index().abs_diff(Self::COUNT / 2)
    }

    /// The column in the same place seen from the other side: `1` and `7` swap.
    #[inline]
    pub(crate) const fn mirrored(self) -> Self {
        Self(Self::COUNT as u8 - 1 - self.0)
    }
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char(char::from(b'1' + self.0))
    }
}

impl fmt::Debug for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Column({self})")
    }
}

/// The error from parsing a string that does not name a column.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("invalid column {input:?}: expected 1 to 7")]
pub struct ParseColumnError {
    input: String,
}

impl FromStr for Column {
    type Err = ParseColumnError;

    /// Parses exactly one digit from `1` to `7`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match *s.as_bytes() {
            [digit @ b'1'..=b'7'] => Ok(Self(digit - b'1')),
            _ => Err(ParseColumnError {
                input: s.to_owned(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_index_accepts_exactly_the_board() {
        for index in (0..100).chain([usize::MAX]) {
            let column = Column::from_index(index);
            assert_eq!(column.map(Column::index), (index < 7).then_some(index));
        }
    }

    #[test]
    fn notation_counts_from_one() {
        for (name, index) in [("1", 0), ("4", 3), ("7", 6)] {
            assert_eq!(name.parse::<Column>().unwrap().index(), index, "{name}");
        }
    }

    #[test]
    fn all_yields_every_column_from_the_left() {
        let indices: Vec<usize> = Column::all().map(Column::index).collect();
        assert_eq!(indices, (0..7).collect::<Vec<_>>());
    }

    #[test]
    fn the_distance_from_the_center_is_the_same_on_both_sides() {
        let distances: Vec<usize> = Column::all().map(Column::distance_from_center).collect();
        assert_eq!(distances, [3, 2, 1, 0, 1, 2, 3]);
    }

    #[test]
    fn display_and_parse_round_trip() {
        for column in Column::all() {
            assert_eq!(column.to_string().parse(), Ok(column));
        }
    }

    #[test]
    fn mirrored_swaps_the_two_sides() {
        let mirrored: Vec<String> = Column::all().map(|c| c.mirrored().to_string()).collect();
        assert_eq!(mirrored, ["7", "6", "5", "4", "3", "2", "1"]);
    }

    #[test]
    fn debug_uses_notation() {
        assert_eq!(format!("{:?}", Column::from_index(3).unwrap()), "Column(4)");
    }

    #[test]
    fn parse_rejects_bad_input() {
        for input in ["", "0", "8", "a", "11", " 1", "1 ", "+1", "é"] {
            let error = input.parse::<Column>().unwrap_err();
            assert_eq!(error.input, input);
        }
    }

    #[test]
    fn parse_error_message_names_the_input() {
        let error = "8".parse::<Column>().unwrap_err();
        assert_eq!(error.to_string(), r#"invalid column "8": expected 1 to 7"#);
    }
}
