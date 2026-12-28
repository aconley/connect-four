"""Checks what Python gets from the Rust code, against the same file read in Python."""

import json
from collections.abc import Sequence
from pathlib import Path
from typing import Literal

import numpy as np
import numpy.typing as npt
import pytest
from c4_rust import GradedPositions
from pydantic import BaseModel

from c4_trainer.net_evaluator import FloatArray

GRADED_FILE = Path(__file__).parents[2] / "crates/c4-solver/graded_positions.jsonl"


class GradedLine(BaseModel):
    """One line of the file."""

    # The columns played, `1` to `7`, one digit each.
    moves: str
    # The exact score of a move into each column, and nothing for a full one.
    scores: list[int | None]


@pytest.fixture(scope="module")
def lines() -> list[GradedLine]:
    return [GradedLine(**json.loads(line)) for line in GRADED_FILE.read_text().splitlines()]


@pytest.fixture(scope="module")
def positions() -> GradedPositions:
    return GradedPositions()


def test_net_inputs_show_the_positions(positions: GradedPositions, lines: list[GradedLine]) -> None:
    expected = np.zeros((len(lines), 3, 6, 7), dtype=np.float32)
    for planes, line in zip(expected, lines, strict=True):
        planes[2] = 1
        heights = [0] * 7
        for turn, digit in enumerate(line.moves):
            column = int(digit) - 1
            # Plane 0 is for the player to move, who played the moves of its parity.
            plane = (len(line.moves) - turn) % 2
            planes[plane, heights[column], column] = 1
            planes[2, heights[column], column] = 0
            heights[column] += 1
    inputs = positions.net_inputs()
    assert inputs.dtype == np.float32
    np.testing.assert_array_equal(inputs, expected)


def _move_scores(lines: list[GradedLine], sign: int, full: float) -> npt.NDArray[np.float32]:
    """The exact scores times `sign`, with `full` for full columns."""
    return np.array(
        [[full if score is None else sign * score for score in line.scores] for line in lines],
        dtype=np.float32,
    )


def _result(score: int) -> int:
    """1 for a win, 0 for a draw and -1 for a loss."""
    return (score > 0) - (score < 0)


def _expected_shares(lines: list[GradedLine], chosen: Sequence[int]) -> tuple[float, float]:
    """The shares of moves without a mistake, and of exact ones."""
    without_mistake = exact = 0
    for line, column in zip(lines, chosen, strict=True):
        score = line.scores[column]
        assert score is not None
        best = max(other for other in line.scores if other is not None)
        without_mistake += _result(score) == _result(best)
        exact += score == best
    return without_mistake / len(lines), exact / len(lines)


def _worst_columns(lines: list[GradedLine]) -> list[int]:
    return [
        line.scores.index(min(score for score in line.scores if score is not None))
        for line in lines
    ]


def test_the_best_moves_get_full_marks(positions: GradedPositions, lines: list[GradedLine]) -> None:
    grades = positions.grade(_move_scores(lines, sign=1, full=-1000))
    assert grades.without_mistake == 1
    assert grades.exact == 1


def test_the_worst_moves_are_graded_as_in_python(
    positions: GradedPositions, lines: list[GradedLine]
) -> None:
    grades = positions.grade(_move_scores(lines, sign=-1, full=-1000))
    without_mistake, exact = _expected_shares(lines, _worst_columns(lines))
    assert grades.without_mistake == pytest.approx(without_mistake)
    assert grades.exact == pytest.approx(exact)


def test_the_stages_are_graded_as_in_python(
    positions: GradedPositions, lines: list[GradedLine]
) -> None:
    grades = positions.grade(_move_scores(lines, sign=-1, full=-1000))
    stages = {"4 to 15": range(4, 16), "16 to 27": range(16, 28), "28 to 39": range(28, 40)}
    expected = {}
    for name, pieces in stages.items():
        stage = [line for line in lines if len(line.moves) in pieces]
        expected[name], _ = _expected_shares(stage, _worst_columns(stage))
    assert list(grades.without_mistake_by_stage) == list(expected)
    assert grades.without_mistake_by_stage == pytest.approx(expected)


def test_a_high_score_for_a_full_column_is_ignored(
    positions: GradedPositions, lines: list[GradedLine]
) -> None:
    assert any(None in line.scores for line in lines)
    grades = positions.grade(_move_scores(lines, sign=1, full=1000))
    assert grades.exact == 1


def test_of_equal_scores_the_leftmost_legal_column_counts(
    positions: GradedPositions, lines: list[GradedLine]
) -> None:
    leftmost = [
        next(column for column, score in enumerate(line.scores) if score is not None)
        for line in lines
    ]
    scores = np.zeros((len(lines), 7), dtype=np.float32)
    # Equal to the other zeros, although its bits differ.
    scores[:, 0] = -0.0
    grades = positions.grade(scores)
    without_mistake, exact = _expected_shares(lines, leftmost)
    assert grades.without_mistake == pytest.approx(without_mistake)
    assert grades.exact == pytest.approx(exact)


@pytest.mark.parametrize(("missing_positions", "columns"), [(0, 6), (1, 7)])
def test_scores_of_the_wrong_shape_are_refused(
    missing_positions: int, columns: int, positions: GradedPositions, lines: list[GradedLine]
) -> None:
    scores = np.zeros((len(lines) - missing_positions, columns), dtype=np.float32)
    with pytest.raises(ValueError, match="shape"):
        positions.grade(scores)


def test_a_score_that_is_not_a_number_is_refused(
    positions: GradedPositions, lines: list[GradedLine]
) -> None:
    scores = np.zeros((len(lines), 7), dtype=np.float32)
    scores[5, 3] = np.nan
    with pytest.raises(ValueError, match="not a number"):
        positions.grade(scores)


def _knows_nothing(planes: FloatArray) -> tuple[FloatArray, FloatArray]:
    """Finds all moves equally promising, and expects draws."""
    return np.zeros((len(planes), 7), np.float32), np.zeros(len(planes), np.float32)


METHODS: list[Literal["puct", "gumbel"]] = ["puct", "gumbel"]


@pytest.mark.parametrize("method", METHODS)
def test_a_search_finds_good_moves_even_without_a_net(
    positions: GradedPositions, method: Literal["puct", "gumbel"]
) -> None:
    grades = positions.grade_search(_knows_nothing, method, 60)
    # A random move is right in about 60%, also late in the game.
    assert grades.without_mistake_by_stage["28 to 39"] > 0.95
    assert grades.without_mistake > 0.75


def test_a_search_shows_the_net_all_positions_at_once(positions: GradedPositions) -> None:
    batches: list[FloatArray] = []

    def evaluate(planes: FloatArray) -> tuple[FloatArray, FloatArray]:
        batches.append(planes)
        return _knows_nothing(planes)

    positions.grade_search(evaluate, "gumbel", 1)
    # First the positions themselves, and then one that follows each, unless the game is over.
    np.testing.assert_array_equal(batches[0], positions.net_inputs())
    assert 0.9 * len(batches[0]) < len(batches[1]) <= len(batches[0])


@pytest.mark.parametrize(
    ("logits", "values", "message"),
    [
        ((0, 6), 0.0, "the policy has the shape"),
        ((1, 7), 0.0, "the policy has the shape"),
        ((0, 7), np.nan, "not a finite number"),
        ((0, 7), np.inf, "not a finite number"),
    ],
)
def test_a_bad_answer_of_the_net_is_an_error(
    positions: GradedPositions, logits: tuple[int, int], values: float, message: str
) -> None:
    more_rows, columns = logits

    def evaluate(planes: FloatArray) -> tuple[FloatArray, FloatArray]:
        shape = (len(planes) + more_rows, columns)
        return np.zeros(shape, np.float32), np.full(len(planes), values, np.float32)

    with pytest.raises(ValueError, match=message):
        positions.grade_search(evaluate, "puct", 5)


def test_an_error_of_the_net_reaches_the_caller(positions: GradedPositions) -> None:
    def evaluate(planes: FloatArray) -> tuple[FloatArray, FloatArray]:
        raise RuntimeError("out of memory")

    with pytest.raises(RuntimeError, match="out of memory"):
        positions.grade_search(evaluate, "puct", 5)


def test_an_unknown_search_method_is_an_error(positions: GradedPositions) -> None:
    with pytest.raises(ValueError, match="there is no search method"):
        positions.grade_search(_knows_nothing, "alpha-beta", 5)  # type: ignore[arg-type]
