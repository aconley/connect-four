"""The parts of the Rust code of Connect 4 that training a net needs."""

from typing import Final, final

import numpy as np
import numpy.typing as npt

__all__ = ["COLUMNS", "INPUT_PLANES", "ROWS", "GradedPositions", "Grades"]

INPUT_PLANES: Final[int]
"""How many planes the net sees of a position."""

ROWS: Final[int]
"""The number of rows of the board."""

COLUMNS: Final[int]
"""The number of columns of the board, which is also the number of moves."""

@final
class GradedPositions:
    """Positions from random games in which the exact result of every move is known, to
    measure a net with. They are the same as for `c4-referee grade`.
    """

    def __new__(cls) -> GradedPositions: ...
    def net_inputs(self) -> npt.NDArray[np.float32]:
        """What the net sees: an array of shape (positions, INPUT_PLANES, ROWS, COLUMNS).

        `net_input.rs` in the Rust crate `c4-alphazero` describes the planes.
        """

    def grade(self, move_scores: npt.NDArray[np.float32]) -> Grades:
        """Plays the legal move with the highest score in each position, and grades it.

        `move_scores` has the shape (positions, COLUMNS). The scores of full columns are
        ignored, and of equal scores the one furthest to the left counts. Raises
        `ValueError` if the shape is another, or any score is not a number, even that of
        a full column: then something is wrong with the net.
        """

@final
class Grades:
    """How good the moves in the graded positions were, as shares from 0 to 1."""

    @property
    def without_mistake(self) -> float:
        """The share of moves that don't give away a win or a draw."""

    @property
    def without_mistake_by_stage(self) -> dict[str, float]:
        """The same share for each stage of the game, in order. The keys name the stages
        by the number of pieces on the board, such as "4 to 15".
        """

    @property
    def exact(self) -> float:
        """The share of moves that no other move beats: they also win as soon, or lose
        as late, as possible.
        """
