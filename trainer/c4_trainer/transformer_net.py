"""A net in which each cell can look at every other cell in every layer.

In a convolutional net, a cell sees only its neighbors, so news travels one cell per
layer. In a transformer it reaches the whole board at once, and the net learns which cells
matter to each other. That could help in the opening of a game, where threats at opposite
ends of the board decide together who runs out of good moves first. In exchange, the net
has to learn that nearby cells belong together, which a convolutional net has built in.

The board becomes a list of 42 tokens, one for each cell of its 6 rows and 7 columns. A
token is the list of a cell's features. The trunk is a stack of blocks, each with two steps:

1. **gather**: each cell takes a weighted average of what the cells of the board have to
   offer (`_Attention`);
2. **think**: each cell works on its own features, all in the same way (`_GatedLayer`).

In a position where a line of three needs one more piece, for example, the empty cell at
its end can gather in one step that the three cells next to it are taken, and then work
out that it wins.
"""

from typing import Literal, Self

import torch
from c4_rust import COLUMNS, INPUT_PLANES, ROWS
from pydantic import PositiveInt, model_validator
from torch import Tensor, nn
from torch.nn import functional

from c4_trainer.heads import policy_head, result_head
from c4_trainer.net import NetOutput, NetSettings, PositionNet

CELLS = ROWS * COLUMNS
"""How many tokens there are. Row by row from the bottom, as in the planes."""

ATTENTION_HEADS = 4
"""How many averages each cell takes side by side. They share the channels."""


class TransformerNet(PositionNet):
    """A net whose trunk is made of transformer blocks."""

    def __init__(self, channels: int, blocks: int) -> None:
        """Creates a net with random weights.

        Args:
            channels: How many features the net keeps for each cell, a multiple of
                `ATTENTION_HEADS`.
            blocks: How many transformer blocks the trunk has.
        """
        super().__init__()
        self.features = nn.Linear(INPUT_PLANES, channels)
        # Tells the cells apart, so that the net can learn what an edge or an odd row means.
        # Small, so that the pieces matter more at first.
        self.place = nn.Parameter(torch.randn(CELLS, channels) * 0.02)
        self.blocks = nn.Sequential(*(_TransformerBlock(channels) for _ in range(blocks)))
        self.normalize = nn.LayerNorm(channels)
        self.policy = policy_head(channels)
        self.result = result_head(channels)

    def forward(self, planes: Tensor) -> NetOutput:
        """Judges a batch of positions, given as planes of shape (batch, 3, 6, 7)."""
        # From one board for each plane to one token for each cell, (batch, 42, channels).
        tokens = self.features(planes.flatten(2).transpose(1, 2)) + self.place
        tokens = self.normalize(self.blocks(tokens))
        # And back to one board for each feature, (batch, channels, 6, 7).
        features = tokens.transpose(1, 2).unflatten(2, (ROWS, COLUMNS))
        return NetOutput(policy=self.policy(features), result=self.result(features))


class TransformerNetSettings(NetSettings):
    """What a transformer is made of."""

    design: Literal["transformer"] = "transformer"
    # The size of the net: how many features it keeps for each cell, and how many blocks
    # it has.
    channels: PositiveInt = 80
    blocks: PositiveInt = 5

    @model_validator(mode="after")
    def _check_that_the_attention_heads_can_share_the_channels(self) -> Self:
        if self.channels % ATTENTION_HEADS != 0:
            raise ValueError(
                f"channels must be a multiple of {ATTENTION_HEADS}, the number of attention heads"
            )
        return self

    def create_net(self) -> TransformerNet:
        """A net with random weights."""
        return TransformerNet(self.channels, self.blocks)


class _TransformerBlock(nn.Module):
    """Lets each cell gather what it needs from the others, then think about it.

    Each of the two steps computes a change to its input, instead of a new value, which
    makes a deep net much easier to train.
    """

    def __init__(self, channels: int) -> None:
        super().__init__()
        self.gather = nn.Sequential(nn.LayerNorm(channels), _Attention(channels))
        self.think = nn.Sequential(nn.LayerNorm(channels), _GatedLayer(channels))

    def forward(self, tokens: Tensor) -> Tensor:
        gathered: Tensor = tokens + self.gather(tokens)
        output: Tensor = gathered + self.think(gathered)
        return output


class _Attention(nn.Module):
    """Gives each cell a weighted average of what all cells have to offer.

    Each cell makes three lists of numbers from its features: a query, what it is looking
    for; a key, what it has; and a value, what it tells those who look at it. The better
    the query of one cell fits the key of another, the more the other's value counts in its
    average. This happens in several attention heads side by side, so that a cell can look
    for several things at once.

    On top of that, each head learns how much to look at a cell for its place relative to
    the own one, such as "one up and one to the right". Lines of four are made of such
    steps, which would be hard to learn from the features.
    """

    def __init__(self, channels: int) -> None:
        super().__init__()
        self.query_key_value = nn.Linear(channels, 3 * channels, bias=False)
        self.output = nn.Linear(channels, channels, bias=False)
        # So that the block changes nothing at first, which makes training steadier.
        nn.init.zeros_(self.output.weight)

        # At first, each head looks mostly at nearby cells, and more at some than at others,
        # at random. In short trials, a net learned faster this way than when all cells
        # counted the same.
        distance = _step_distances()
        self.step_weights = nn.Parameter(torch.randn(ATTENTION_HEADS, len(distance)) - distance)
        # Moves to the device together with the net, but is not saved with it.
        self.register_buffer("steps", _steps_between_cells(), persistent=False)
        self.steps: Tensor

    def forward(self, tokens: Tensor) -> Tensor:
        # Three tensors of shape (batch, heads, 42, channels / heads).
        query, key, value = (
            part.unflatten(2, (ATTENTION_HEADS, -1)).transpose(1, 2)
            for part in self.query_key_value(tokens).chunk(3, dim=2)
        )
        # PyTorch adds the weights of the steps to how well each query fits each key, before
        # a softmax turns the sums into shares.
        average = functional.scaled_dot_product_attention(
            query, key, value, attn_mask=self.step_weights[:, self.steps]
        )
        output: Tensor = self.output(average.transpose(1, 2).flatten(2))
        return output


def _steps_between_cells() -> Tensor:
    """Numbers the steps that lead from one cell to another.

    The board has 6 rows and 7 columns, so 42 cells, and each cell can look at every cell,
    itself included. This returns a table of shape (42, 42). The entry in row `a` and
    column `b` is the number of the step from cell `a` to cell `b`. Equal steps have the same
    number: from the bottom left corner to the cell diagonally above it is the same step as
    from there to the next one. So the net learns one weight for each of the 143 different
    steps, not one for each of the 1,764 pairs of cells.
    """
    cells = torch.arange(CELLS)
    row, column = cells // COLUMNS, cells % COLUMNS
    # From -5 to 5, and from -6 to 6.
    up = row[None, :] - row[:, None]
    right = column[None, :] - column[:, None]
    # Count from zero, one row of steps after the other.
    return (up + ROWS - 1) * (2 * COLUMNS - 1) + right + COLUMNS - 1


def _step_distances() -> Tensor:
    """How far each step goes, in the order of the numbers of `_steps_between_cells`.

    A diagonal step to a cell that touches the own one also has the distance 1.
    """
    up = torch.arange(-(ROWS - 1), ROWS)
    right = torch.arange(-(COLUMNS - 1), COLUMNS)
    return torch.maximum(up[:, None].abs(), right[None, :].abs()).flatten()


class _GatedLayer(nn.Module):
    """Works on each cell by itself, with one set of features scaling another.

    This is the SwiGLU of recent transformers.
    """

    def __init__(self, channels: int) -> None:
        super().__init__()
        # The usual size, which has about as many weights as the older design without a gate
        # and four times the channels.
        hidden = 8 * channels // 3
        self.gate = nn.Linear(channels, hidden, bias=False)
        self.features = nn.Linear(channels, hidden, bias=False)
        self.output = nn.Linear(hidden, channels, bias=False)
        # As in `_Attention`, the block changes nothing at first.
        nn.init.zeros_(self.output.weight)

    def forward(self, tokens: Tensor) -> Tensor:
        output: Tensor = self.output(functional.silu(self.gate(tokens)) * self.features(tokens))
        return output
