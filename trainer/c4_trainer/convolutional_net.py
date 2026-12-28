"""A net of layers of small filters.

The main part, the trunk, turns the planes into features of each cell. In each
layer, a cell sees its neighbors, so that news travels one cell per layer. Two small
outputs, called heads, read the policy and the result off those features.
"""

from typing import Literal

from c4_rust import COLUMNS, INPUT_PLANES, ROWS
from pydantic import PositiveInt
from torch import Tensor, nn
from torch.nn import functional

from c4_trainer.net import RESULTS, NetOutput, NetSettings, PositionNet


class ConvolutionalNet(PositionNet):
    """A net whose trunk is made of residual blocks of 3x3 filters."""

    def __init__(self, channels: int, blocks: int) -> None:
        """Creates a net with random weights.

        Args:
            channels: How many features the net keeps for each cell.
            blocks: How many residual blocks the trunk has.
        """
        super().__init__()
        self.trunk = _convolutional_trunk(channels, blocks)
        # One filter that covers a whole column. It has the same weights for every
        # column, so what it learns about one column helps in the others. The trunk's
        # features already know where on the board they are, because the empty-cells
        # plane shows the edges.
        self.policy = nn.Sequential(nn.Conv2d(channels, 1, kernel_size=(ROWS, 1)), nn.Flatten())
        # The result depends on the whole board, so it has layers that see all of it.
        self.result = nn.Sequential(
            nn.Flatten(),
            nn.Linear(channels * ROWS * COLUMNS, channels),
            nn.SiLU(),
            nn.Linear(channels, RESULTS),
        )

    def forward(self, planes: Tensor) -> NetOutput:
        """Judges a batch of positions, given as planes of shape (batch, 3, 6, 7)."""
        features = self.trunk(planes)
        return NetOutput(policy=self.policy(features), result=self.result(features))


class ConvolutionalNetSettings(NetSettings):
    """What a convolutional net is made of."""

    design: Literal["convolutional"] = "convolutional"
    # The size of the net: how many features it keeps for each cell, and how many
    # residual blocks it has.
    channels: PositiveInt = 64
    blocks: PositiveInt = 6

    def create_net(self) -> ConvolutionalNet:
        """A net with random weights."""
        return ConvolutionalNet(self.channels, self.blocks)


def _convolutional_trunk(channels: int, blocks: int) -> nn.Sequential:
    """Turns the planes into features of each cell, of shape (batch, channels, 6, 7)."""
    return nn.Sequential(
        _neighborhood_layer(INPUT_PLANES, channels),
        nn.BatchNorm2d(channels),
        # In British Squares, this learned a little better than ReLU on positions with
        # known results, and ran about as fast.
        nn.SiLU(),
        *(_ResidualBlock(channels) for _ in range(blocks)),
    )


class _ResidualBlock(nn.Module):
    """Two layers that compute a change to their input, instead of a new value.

    Each block only has to learn what to add to what is already known, which makes a
    deep net much easier to train.
    """

    def __init__(self, channels: int) -> None:
        super().__init__()
        self.change = nn.Sequential(
            _neighborhood_layer(channels, channels),
            nn.BatchNorm2d(channels),
            nn.SiLU(),
            _neighborhood_layer(channels, channels),
            nn.BatchNorm2d(channels),
        )

    def forward(self, features: Tensor) -> Tensor:
        return functional.silu(features + self.change(features))


def _neighborhood_layer(inputs: int, outputs: int) -> nn.Conv2d:
    """A layer in which each cell sees itself and the eight cells around it."""
    # The batch normalization that follows adds its own bias. Beyond the edge there is
    # nothing.
    return nn.Conv2d(inputs, outputs, kernel_size=3, padding=1, bias=False)
