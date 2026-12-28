from pathlib import Path

import numpy as np
import pytest
import torch

from c4_trainer.convolutional_net import ConvolutionalNet
from c4_trainer.self_play import Examples, SearchMethod, SelfPlaySettings, self_play

EMPTY_PLANE = 2


def _play(method: SearchMethod = "gumbel", seed: int = 0) -> Examples:
    settings = SelfPlaySettings(
        method=method, simulations=4, games=6, most_random_moves=0, parallel_games=4
    )
    torch.manual_seed(0)
    return self_play(ConvolutionalNet(channels=8, blocks=1), settings, seed)


@pytest.mark.parametrize("method", ["puct", "gumbel"])
def test_the_examples_describe_possible_positions(method: SearchMethod) -> None:
    examples = _play(method)
    # A won game has at least 7 pieces, and was searched before each.
    assert len(examples) >= 6 * 7
    assert examples.planes.shape == (len(examples), 3, 6, 7)
    assert examples.policy.shape == (len(examples), 7)
    # Every cell has exactly one state, and the sides take turns.
    assert (examples.planes.sum(axis=1) == 1).all()
    own, opponent, _ = examples.planes.sum(axis=(2, 3), dtype=int).T
    assert np.isin(opponent - own, [0, 1]).all()
    assert (np.count_nonzero(own + opponent == 0)) == 6
    # The policy is a probability for each column with room.
    np.testing.assert_allclose(examples.policy.sum(axis=1), 1, atol=1e-5)
    full = examples.planes[:, EMPTY_PLANE, -1] == 0
    assert (examples.policy[full] == 0).all()


def test_the_results_are_those_of_the_player_to_move() -> None:
    # The winner made the last move of a game, so in its last position it was the
    # winner's turn, and in the one before that the loser's. (Forced moves are not in the
    # examples, but these games end before there are any.)
    examples = _play()
    pieces = (1 - examples.planes[:, EMPTY_PLANE]).sum(axis=(1, 2), dtype=int)
    starts = np.flatnonzero(pieces == 0)
    last = np.append(starts[1:], len(examples)) - 1
    assert set(examples.result[last]) <= {0, 1}
    assert set(examples.result[last - 1]) <= {1, 2}


def test_most_games_start_with_random_moves() -> None:
    net = ConvolutionalNet(channels=8, blocks=1)
    settings = SelfPlaySettings(simulations=1, games=60, most_random_moves=3, parallel_games=60)
    examples = self_play(net, settings, seed=0)
    from_empty_board = (examples.planes[:, EMPTY_PLANE].all(axis=(1, 2))).sum()
    # A quarter is expected.
    assert 5 <= from_empty_board <= 30


def test_the_seed_decides_the_games() -> None:
    net = ConvolutionalNet(channels=8, blocks=1)
    settings = SelfPlaySettings(simulations=4, games=3, parallel_games=3)
    first, again, other = (self_play(net, settings, seed) for seed in (1, 1, 2))
    np.testing.assert_array_equal(first.planes, again.planes)
    assert first.planes.shape != other.planes.shape or (first.planes != other.planes).any()


def test_saved_examples_come_back_the_same(tmp_path: Path) -> None:
    examples = _play()
    examples.save(tmp_path / "games.npz")
    loaded = Examples.load(tmp_path / "games.npz")
    for name in ("planes", "policy", "result"):
        before, after = getattr(examples, name), getattr(loaded, name)
        np.testing.assert_array_equal(before, after)
        assert before.dtype == after.dtype
