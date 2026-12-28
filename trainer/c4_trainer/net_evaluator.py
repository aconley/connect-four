"""Runs a net for our Rust code, which calls it from its tree searches."""

from collections.abc import Callable, Iterator
from contextlib import contextmanager

import numpy as np
import numpy.typing as npt
import torch

from c4_trainer.net import PositionNet

FloatArray = npt.NDArray[np.float32]

Evaluate = Callable[[FloatArray], tuple[FloatArray, FloatArray]]
"""Judges a batch of positions, given as planes of shape (batch, 3, 6, 7).

It returns the policy as logits, of shape (batch, 7), and the value for the player to
move, of shape (batch,): the probability of a win minus that of a loss.
"""


@contextmanager
def net_evaluator(net: PositionNet) -> Iterator[Evaluate]:
    """Lends out `net` as a function, on the device that it is on.

    Meanwhile it is in the mode for playing. Afterwards it is back in the mode that it was
    in.
    """
    device = next(net.parameters()).device

    @torch.inference_mode()
    def evaluate(planes: FloatArray) -> tuple[FloatArray, FloatArray]:
        output = net(torch.from_numpy(planes).to(device))
        win, _, loss = output.result.softmax(dim=1).unbind(dim=1)
        return output.policy.numpy(force=True), (win - loss).numpy(force=True)

    was_training = net.training
    # Batch normalization works differently in training.
    net.eval()
    try:
        yield evaluate
    finally:
        net.train(was_training)
