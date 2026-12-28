//! What the neural net sees of a position.

use c4_core::{Cell, Column, Position, Row};

/// How many planes a [`NetInput`] has.
pub const INPUT_PLANES: usize = 3;

/// A position as the neural net sees it: planes of 6x7 numbers, the way a picture has
/// a plane for each color. `input[plane][row][column]` is 1 or 0, with row 0 at the
/// bottom and column 0 on the left.
///
/// | plane | holds a 1 where |
/// |---|---|
/// | 0 | the player to move has a piece |
/// | 1 | the opponent has a piece |
/// | 2 | the cell is empty |
///
/// The net is never told which side is to move, because it makes no difference: with the
/// colors swapped, the same moves win. So whatever the net learns playing one side, it
/// knows for the other too.
///
/// The empty cells follow from the pieces, but the filters of a convolutional net also
/// look past the edge of the board, where they see only zeros. Without plane 2, that
/// would look the same as empty cells.
pub type NetInput = [[[f32; Column::COUNT]; Row::COUNT]; INPUT_PLANES];

/// Describes `position` to the net.
pub fn net_input(position: &Position) -> NetInput {
    let mut input = [[[0.0; Column::COUNT]; Row::COUNT]; INPUT_PLANES];
    for cell in Cell::all() {
        let plane = match position.piece_at(cell) {
            Some(side) if side == position.to_move() => 0,
            Some(_) => 1,
            None => 2,
        };
        input[plane][cell.row.index()][cell.column.index()] = 1.0;
    }
    input
}

#[cfg(test)]
mod tests {
    use c4_test_positions::position;

    use super::*;

    /// Draws `input` with the top row first: `x` for the player to move, `o` for the
    /// opponent and `.` for empty cells.
    fn drawing(input: &NetInput) -> [String; Row::COUNT] {
        std::array::from_fn(|line| {
            let row = Row::COUNT - 1 - line;
            let symbols = (0..Column::COUNT).map(|column| {
                match [0, 1, 2].map(|plane| input[plane][row][column]) {
                    [1.0, 0.0, 0.0] => "x",
                    [0.0, 1.0, 0.0] => "o",
                    [0.0, 0.0, 1.0] => ".",
                    other => panic!("{other:?} in row {row}, column {column}"),
                }
            });
            symbols.collect::<Vec<_>>().join(" ")
        })
    }

    #[test]
    fn the_player_to_move_sees_its_own_pieces_first() {
        // The first side has played 1 and 4, and the second side 4. It is to move.
        assert_eq!(
            drawing(&net_input(&position("144"))),
            [
                ". . . . . . .",
                ". . . . . . .",
                ". . . . . . .",
                ". . . . . . .",
                ". . . o . . .",
                "o . . x . . .",
            ]
        );
        // One move later, the other side is to move, and the colors swap.
        assert_eq!(
            drawing(&net_input(&position("1447"))),
            [
                ". . . . . . .",
                ". . . . . . .",
                ". . . . . . .",
                ". . . . . . .",
                ". . . x . . .",
                "x . . o . . o",
            ]
        );
    }

    #[test]
    fn a_full_column_reaches_the_top_row() {
        assert_eq!(
            drawing(&net_input(&position("222222"))),
            [
                ". o . . . . .",
                ". x . . . . .",
                ". o . . . . .",
                ". x . . . . .",
                ". o . . . . .",
                ". x . . . . .",
            ]
        );
    }
}
