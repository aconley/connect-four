import numpy as np
import pytest
import torch
from torch import Tensor, nn

from c4_trainer.convolutional_net import ConvolutionalNet
from c4_trainer.net import NetOutput, PositionNet
from c4_trainer.self_play import Examples
from c4_trainer.training import TrainingSettings, train


class _FixedAnswer(PositionNet):
    """Gives the same answer to every position. It is all that it can learn."""

    def __init__(self) -> None:
        super().__init__()
        self.policy = nn.Parameter(torch.zeros(7))
        self.result = nn.Parameter(torch.zeros(3))

    def forward(self, planes: Tensor) -> NetOutput:
        batch = len(planes)
        return NetOutput(self.policy.expand(batch, 7), self.result.expand(batch, 3))


def _examples(policy: list[float], result: int, full_columns: tuple[int, ...] = ()) -> Examples:
    """One position, with the given columns full of the opponent's pieces."""
    planes = np.zeros((1, 3, 6, 7), np.uint8)
    planes[:, 2] = 1
    for column in full_columns:
        planes[0, 2, :, column] = 0
        planes[0, 1, :, column] = 1
    return Examples(planes, np.array([policy], np.float32), np.array([result], np.uint8))


def _train_fixed_answer(rounds: list[Examples], steps: int) -> tuple[Tensor, Tensor]:
    """The probabilities that the net learns to give."""
    net = _FixedAnswer()
    train(net, torch.optim.Adam(net.parameters(), lr=0.05), rounds, steps, 64, seed=0)
    return net.policy.detach().softmax(0), net.result.detach().softmax(0)


def test_the_first_losses_are_those_of_a_guess() -> None:
    net = _FixedAnswer()
    optimizer = torch.optim.Adam(net.parameters(), lr=0)
    # Two of the seven columns are full, on both sides so that the mirror image is alike.
    examples = _examples([0, 0, 0, 1, 0, 0, 0], result=0, full_columns=(0, 6))
    losses = train(net, optimizer, [examples], steps=3, batch_size=8, seed=0)
    assert losses.policy == pytest.approx(np.log(5), abs=1e-5)
    assert losses.result == pytest.approx(np.log(3), abs=1e-5)


def test_a_net_learns_the_policy_and_its_mirror_image() -> None:
    policy, _ = _train_fixed_answer([_examples([0.5, 0.3, 0, 0.2, 0, 0, 0], result=0)], 500)
    # It sees each half of the time, so it learns the average.
    expected = [0.25, 0.15, 0, 0.2, 0, 0.15, 0.25]
    np.testing.assert_allclose(policy, expected, atol=0.04)


def test_a_net_learns_how_often_each_result_comes() -> None:
    even = [1 / 7] * 7
    # Two rounds of games: a draw, and three positions that were lost.
    lost = _examples(even, result=2)
    rounds = [_examples(even, result=1), lost, lost, lost]
    _, result = _train_fixed_answer(rounds, 500)
    np.testing.assert_allclose(result, [0, 0.25, 0.75], atol=0.06)


def test_training_changes_the_weights_in_the_mode_for_training() -> None:
    torch.manual_seed(0)
    net = ConvolutionalNet(channels=8, blocks=1)
    net.eval()
    examples = _examples([0, 0, 0, 1, 0, 0, 0], result=0)
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.01)
    early = train(net, optimizer, [examples], steps=5, batch_size=16, seed=0)
    late = train(net, optimizer, [examples], steps=20, batch_size=16, seed=1)
    assert late.policy < early.policy
    assert late.result < early.result
    assert net.training


def test_the_learning_rate_falls_after_the_given_rounds() -> None:
    settings = TrainingSettings(learning_rate=0.01, lower_rate_after=(2, 4))
    rates = [settings.learning_rate_in(this_round) for this_round in range(1, 7)]
    assert rates == pytest.approx([0.01, 0.01, 0.001, 0.001, 0.0001, 0.0001])


def test_the_learning_rate_stays_the_same_by_default() -> None:
    settings = TrainingSettings()
    assert settings.learning_rate_in(1) == settings.learning_rate_in(1000) == 1e-3
