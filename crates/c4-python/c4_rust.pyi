"""The parts of the Rust code of Connect 4 that training a net needs."""

from collections.abc import Callable
from typing import Final, Literal, final

import numpy as np
import numpy.typing as npt

__all__ = [
    "COLUMNS",
    "INPUT_PLANES",
    "ROWS",
    "GradedPositions",
    "Grades",
    "SelfPlayExamples",
    "play_against_itself",
]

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

    def grade_search(
        self,
        evaluate: Callable[
            [npt.NDArray[np.float32]], tuple[npt.NDArray[np.float32], npt.NDArray[np.float32]]
        ],
        method: Literal["puct", "gumbel"],
        simulations: int,
    ) -> Grades:
        """Plays the move that a tree search finds in each position, and grades it.

        `evaluate` runs the net on a batch of positions, given as `net_inputs` gives them.
        It returns the logits of the moves, of shape (batch, COLUMNS), and how each game
        will probably end for the player to move, from -1 for a loss to 1 for a win, of
        shape (batch,). `method` is "puct" or "gumbel". Each search looks at up to
        `simulations` positions, at least 1. Raises `ValueError` if the arrays have other
        shapes, or hold anything that is not a finite number.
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

def play_against_itself(
    evaluate: Callable[
        [npt.NDArray[np.float32]], tuple[npt.NDArray[np.float32], npt.NDArray[np.float32]]
    ],
    *,
    method: Literal["puct", "gumbel"],
    simulations: int,
    num_games: int,
    most_random_moves: int,
    num_parallel_games: int,
    seed: int,
) -> SelfPlayExamples:
    """Lets a net play against itself, and returns every position in which there was more
    than one legal move, to learn from.

    `evaluate` runs the net, and `method` and `simulations` say how to search for each
    move, all as for `GradedPositions.grade_search`. Each game starts with a random number of
    random moves, from 0 to `most_random_moves`, which are not among the positions to learn
    from. `num_parallel_games` of the `num_games` games are played side by side, and that
    many positions is what `evaluate` mostly gets at once. The same `seed` gives the same
    games, if the net gives the same answers.
    """

@final
class SelfPlayExamples:
    """Positions from self-play, and what the net should have said about them."""

    @property
    def planes(self) -> npt.NDArray[np.float32]:
        """What the net sees: an array of shape (positions, INPUT_PLANES, ROWS, COLUMNS)."""

    @property
    def policy(self) -> npt.NDArray[np.float32]:
        """The probability that the search gave each move, of shape (positions, COLUMNS).
        0 for full columns.
        """

    @property
    def result(self) -> npt.NDArray[np.int64]:
        """How the game ended for the player to move, of shape (positions,): 0 for a win, 1
        for a draw and 2 for a loss.
        """
