"""Trains a net on positions from self-play.

The net learns to give the answers that it should have given: the moves that the search
preferred, and how the game ended. For both, the loss is the cross-entropy, which is
lowest when the net's probabilities match those of the examples.

A position and its mirror image have the same result and mirrored moves. So the net sees
each position in one of the two ways at random, and learns about both.
"""

from collections.abc import Sequence
from dataclasses import dataclass
from typing import Any

import numpy as np
import numpy.typing as npt
import torch
from pydantic import BaseModel, ConfigDict, PositiveFloat, PositiveInt
from torch import Tensor
from torch.nn import functional

from c4_trainer.graphics_card import use_16_bits_if_cuda
from c4_trainer.net import PositionNet
from c4_trainer.self_play import Examples

EMPTY_PLANE = 2


class TrainingSettings(BaseModel):
    """How a net learns from the games."""

    # Unknown names are errors, so that a misspelled setting is not just ignored.
    model_config = ConfigDict(extra="forbid", frozen=True)

    # How many rounds of games to learn from: the latest ones.
    window: PositiveInt = 10
    # How often to train on each position, on average.
    uses: PositiveInt = 8
    # How many positions to train on in each step.
    batch_size: PositiveInt = 512
    # How far each step changes the net, at the start of a run.
    learning_rate: PositiveFloat = 1e-3
    # After each of these rounds, the learning rate falls to a tenth. Large steps learn fast,
    # and later small ones let the net settle.
    lower_rate_after: tuple[PositiveInt, ...] = ()

    def learning_rate_in(self, this_round: int) -> float:
        """The learning rate in a round, which counts from 1."""
        drops = sum(this_round > last_round for last_round in self.lower_rate_after)
        return self.learning_rate * 0.1**drops


@dataclass(frozen=True)
class Losses:
    """The loss of each answer of the net, averaged over the positions."""

    policy: float
    result: float


@dataclass(frozen=True)
class _Batch:
    """Some examples, on the device of the net."""

    planes: Tensor
    policy: Tensor
    result: Tensor


def train(
    net: PositionNet,
    optimizer: torch.optim.Optimizer,
    rounds: Sequence[Examples],
    steps: int,
    batch_size: int,
    seed: int,
) -> Losses:
    """Improves `net` in `steps` steps, each on `batch_size` random positions of `rounds`.

    Returns the average losses along the way.
    """
    device = next(net.parameters()).device
    # All positions fit into the memory of a graphics card, and picking them there is fast.
    everything = _Batch(
        planes=_joined([examples.planes for examples in rounds]).to(device),
        policy=_joined([examples.policy for examples in rounds]).to(device),
        result=_joined([examples.result for examples in rounds]).to(device),
    )
    random = torch.Generator(device).manual_seed(seed)
    net.train()
    totals = torch.zeros(2, device=device)
    for _ in range(steps):
        batch = _random_batch(everything, batch_size, random)
        with use_16_bits_if_cuda(net):
            losses = _losses(net, batch)
        optimizer.zero_grad()
        losses.sum().backward()  # type: ignore[no-untyped-call]
        optimizer.step()
        totals += losses.detach()
    return Losses(*(totals / steps).tolist())


def _joined(arrays: Sequence[npt.NDArray[Any]]) -> Tensor:
    """The arrays as one tensor, one after the other."""
    return torch.from_numpy(np.concatenate(arrays))


def _random_batch(examples: _Batch, size: int, random: torch.Generator) -> _Batch:
    """Picks `size` positions, and mirrors about half of them."""
    device = random.device
    picked = torch.randint(len(examples.result), (size,), generator=random, device=device)
    mirrored = torch.rand(size, generator=random, device=device) < 0.5
    planes, policy = examples.planes[picked], examples.policy[picked]
    # The last dimension of both is the column.
    return _Batch(
        planes=torch.where(mirrored[:, None, None, None], planes.flip(-1), planes).float(),
        policy=torch.where(mirrored[:, None], policy.flip(-1), policy),
        result=examples.result[picked].long(),
    )


def _losses(net: PositionNet, batch: _Batch) -> Tensor:
    """The losses of the policy and of the result."""
    output = net(batch.planes)
    # Only legal moves take part in the softmax, as when the net is used. A column is full
    # when its top cell is not empty.
    full = batch.planes[:, EMPTY_PLANE, -1] == 0
    # Not minus infinity, which times the probability 0 in the example is not a number.
    policy = output.policy.masked_fill(full, -1e9)
    return torch.stack(
        [
            functional.cross_entropy(policy, batch.policy),
            functional.cross_entropy(output.result, batch.result),
        ]
    )
