"""What every design of the neural net has in common.

A net judges positions. It sees a batch of them as planes, the way a picture has a
plane for each color, and gives two answers for each:

- **policy**: how promising each move looks;
- **result**: whether the player to move will win, draw or lose.

Everything is from the point of view of the player to move, so there is no input
for whose turn it is.

Each design lives in a module of its own, and is chosen by name in the settings. The
rest of the program, such as export and grading, and later training, knows only the
interface here. To add a design, write a module with a net (a subclass of
`PositionNet`) and its settings (a subclass of `NetSettings`), and add the settings to
`AnyNetSettings` in `config.py`.
"""

from abc import ABC, abstractmethod
from typing import NamedTuple

from pydantic import BaseModel, ConfigDict
from torch import Tensor, nn

RESULTS = 3
"""Win, draw and loss, in this order."""


class NetOutput(NamedTuple):
    """The answers for a batch of positions.

    All are logits: a softmax over the last dimension turns them into
    probabilities.
    """

    policy: Tensor
    """Shape (batch, 7), column by column from the left. The net also gives full
    columns a number, which has to be left out."""
    result: Tensor
    """Shape (batch, 3)."""


class PositionNet(nn.Module, ABC):
    """A net that judges positions."""

    @abstractmethod
    def forward(self, planes: Tensor) -> NetOutput:
        """Judges a batch of positions, given as planes of shape (batch, 3, 6, 7)."""


class NetSettings(BaseModel, ABC):
    """What a net of one design is made of."""

    # Unknown names are errors, so that a misspelled setting is not just ignored.
    model_config = ConfigDict(extra="forbid", frozen=True)

    @abstractmethod
    def create_net(self) -> PositionNet:
        """A net with random weights."""
