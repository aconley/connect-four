"""The neural net that judges positions for the tree search.

The net sees the board as five 5x5 planes of numbers, the way a picture has a
plane for each color. Its main part, the trunk, turns them into features of each
square. There are two designs for it:

- **convolutional**: layers of small filters, in which each square sees its
  neighbors, so that news travels one square per layer;
- **transformer**: layers in which each square sees the whole board, and decides
  itself which squares to look at.

Four small outputs, called heads, read their answers off those features:

- **policy**: how promising a placement on each square looks;
- **result**: whether the player to move will win, draw or lose;
- **score**: by how many squares they will win or lose, before komi;
- **ownership**: who will hold each square at the end.

Play needs only the first two. The other two exist to teach: the game's result is
a single answer for the whole board, while the final board says which squares were
won and lost. A net that has to predict it learns features that help the result
too.

Everything is from the point of view of the player to move, so there is no input
for whose turn it is.
"""

from enum import StrEnum
from typing import NamedTuple

import torch
from torch import Tensor, nn
from torch.nn import functional

BOARD_SIZE = 5
SQUARE_COUNT = BOARD_SIZE * BOARD_SIZE

INPUT_PLANES = 5
"""The planes that `NetInput::planes` in the Rust crate `c4-az` writes, in this order:
own pieces, opponent's pieces, squares open to the player to move, squares open to
the opponent, and the komi for the player to move on every square."""

KOMI_PLANE = 4
KOMI_SCALE = 5.0
"""The komi is divided by this, to bring it to about the size of the other planes,
which hold zeros and ones."""

RESULTS = 3
"""Win, draw and loss, in this order."""

MARGINS = 2 * SQUARE_COUNT + 1
"""The final margins from -25 to 25, in this order."""

ATTENTION_HEADS = 4
"""How many heads each attention layer of a transformer has. They share the channels."""

OWNERS = 3
"""The player to move, the opponent, and nobody, in this order."""


class RulesPreset(StrEnum):
    """The variants, named as on the command line of the Rust programs."""

    SQUARES = "squares"
    DONUTS = "donuts"


class TrunkDesign(StrEnum):
    """How a net turns the board into features of each square."""

    CONVOLUTIONAL = "convolutional"
    TRANSFORMER = "transformer"


class NetOutput(NamedTuple):
    """The answers for a batch of positions.

    All are logits: a softmax over the last dimension turns them into
    probabilities. For ownership it is dimension 1.
    """

    policy: Tensor
    """Shape (batch, 25), in the order of `Square::index`: a1, b1, ... e5. The net
    also gives illegal placements a number, which has to be left out."""
    result: Tensor
    """Shape (batch, 3)."""
    score: Tensor
    """Shape (batch, 51)."""
    ownership: Tensor
    """Shape (batch, 3, 5, 5)."""


class BoardNet(nn.Module):
    """A small net for one variant.

    The variants need separate nets, because the edges of the Donuts board are
    joined. The trunk there wraps around the edges, exactly like the rules do, so a
    shifted position gets the shifted features.
    """

    def __init__(
        self,
        rules: RulesPreset,
        channels: int,
        blocks: int,
        design: TrunkDesign = TrunkDesign.CONVOLUTIONAL,
    ) -> None:
        """Creates a net with random weights.

        Args:
            rules: The variant to play.
            channels: How many features the net keeps for each square.
            blocks: How many residual blocks the trunk has.
            design: What the blocks are made of.
        """
        super().__init__()
        self.rules = rules
        self.trunk = (
            _transformer_trunk(rules, channels, blocks)
            if design is TrunkDesign.TRANSFORMER
            else _convolutional_trunk(rules, channels, blocks)
        )
        self.policy = nn.Sequential(nn.Conv2d(channels, 1, kernel_size=1), nn.Flatten())
        self.ownership = nn.Conv2d(channels, OWNERS, kernel_size=1)
        # The result and the score depend on the whole board, so they share a layer
        # that sees all of it.
        self.summary = nn.Sequential(
            nn.Flatten(), nn.Linear(channels * SQUARE_COUNT, channels), nn.SiLU()
        )
        self.result = nn.Linear(channels, RESULTS)
        self.score = nn.Linear(channels, MARGINS)

        scale = torch.ones(INPUT_PLANES, 1, 1)
        scale[KOMI_PLANE] = 1 / KOMI_SCALE
        self.register_buffer("input_scale", scale, persistent=False)
        self.input_scale: Tensor

    def forward(self, planes: Tensor) -> NetOutput:
        """Judges a batch of positions, given as planes of shape (batch, 5, 5, 5)."""
        features = self.trunk(planes * self.input_scale)
        summary = self.summary(features)
        return NetOutput(
            policy=self.policy(features),
            result=self.result(summary),
            score=self.score(summary),
            ownership=self.ownership(features),
        )


def _convolutional_trunk(rules: RulesPreset, channels: int, blocks: int) -> nn.Sequential:
    return nn.Sequential(
        _neighborhood_layer(rules, INPUT_PLANES, channels),
        nn.BatchNorm2d(channels),
        # Learned a little better than ReLU on positions with known results, and runs
        # about as fast.
        nn.SiLU(),
        *(_ResidualBlock(rules, channels) for _ in range(blocks)),
    )


class _ResidualBlock(nn.Module):
    """Two layers that compute a change to their input, instead of a new value.

    Each block only has to learn what to add to what is already known, which makes a
    deep net much easier to train.
    """

    def __init__(self, rules: RulesPreset, channels: int) -> None:
        super().__init__()
        self.change = nn.Sequential(
            _neighborhood_layer(rules, channels, channels),
            nn.BatchNorm2d(channels),
            nn.SiLU(),
            _neighborhood_layer(rules, channels, channels),
            nn.BatchNorm2d(channels),
        )

    def forward(self, features: Tensor) -> Tensor:
        return functional.silu(features + self.change(features))


def _neighborhood_layer(rules: RulesPreset, inputs: int, outputs: int) -> nn.Conv2d:
    """A layer in which each square sees itself and the eight squares around it."""
    # The batch normalization that follows adds its own bias.
    if rules is RulesPreset.DONUTS:
        return _WrappingConv2d(inputs, outputs, kernel_size=3, bias=False)
    # Beyond the edge there is nothing.
    return nn.Conv2d(inputs, outputs, kernel_size=3, padding=1, bias=False)


class _WrappingConv2d(nn.Conv2d):
    """A layer of 3x3 filters for a board whose opposite edges are joined.

    PyTorch can do this itself, with `padding_mode="circular"`. But ONNX Runtime
    pads on a single processor core, which makes the whole net about half as fast.
    """

    def forward(self, features: Tensor) -> Tensor:
        # Surround the board with a copy of the opposite edges, which makes it 7x7,
        # by looking up for each of the 49 squares which of the 25 it shows.
        around = torch.arange(-1, BOARD_SIZE + 1, device=features.device) % BOARD_SIZE
        squares = (around[:, None] * BOARD_SIZE + around).flatten()
        size = BOARD_SIZE + 2
        wrapped = features.flatten(2).index_select(2, squares)
        return super().forward(wrapped.reshape(-1, self.in_channels, size, size))


def _transformer_trunk(rules: RulesPreset, channels: int, blocks: int) -> nn.Sequential:
    return nn.Sequential(
        _SquaresAsTokens(rules, channels),
        *(_TransformerBlock(rules, channels) for _ in range(blocks)),
        nn.LayerNorm(channels),
        _TokensAsBoard(),
    )


class _SquaresAsTokens(nn.Module):
    """Turns the planes into a list of 25 tokens, one for each square.

    A token is the list of a square's features. The shape becomes (batch, 25, channels).
    """

    def __init__(self, rules: RulesPreset, channels: int) -> None:
        super().__init__()
        self.features = nn.Linear(INPUT_PLANES, channels)
        # Tells the squares apart, so that the net can learn what an edge or a corner
        # means. On the Donuts board, all squares are alike.
        self.place = (
            None
            if rules is RulesPreset.DONUTS
            else nn.Parameter(torch.randn(SQUARE_COUNT, channels) * 0.02)
        )

    def forward(self, planes: Tensor) -> Tensor:
        tokens: Tensor = self.features(planes.flatten(2).transpose(1, 2))
        return tokens if self.place is None else tokens + self.place


class _TokensAsBoard(nn.Module):
    """Turns the list of tokens back into boards, of shape (batch, channels, 5, 5)."""

    def forward(self, tokens: Tensor) -> Tensor:
        return tokens.transpose(1, 2).reshape(-1, tokens.shape[2], BOARD_SIZE, BOARD_SIZE)


class _TransformerBlock(nn.Module):
    """Lets each square gather what it needs from the others, then think about it.

    Like a residual block, each of the two steps computes a change to its input.
    """

    def __init__(self, rules: RulesPreset, channels: int) -> None:
        super().__init__()
        self.gather = nn.Sequential(nn.LayerNorm(channels), _Attention(rules, channels))
        self.think = nn.Sequential(nn.LayerNorm(channels), _GatedLayer(channels))

    def forward(self, tokens: Tensor) -> Tensor:
        gathered: Tensor = tokens + self.gather(tokens)
        output: Tensor = gathered + self.think(gathered)
        return output


class _Attention(nn.Module):
    """Gives each square a weighted average of what all squares have to offer.

    Each square makes three lists of numbers from its features: a query, what it is
    looking for; a key, what it has; and a value, what it tells those who look at it.
    The better the query of one square fits the key of another, the more the other's
    value counts in its average. This happens in several heads side by side, so that a
    square can look for several things at once.

    On top of that, each head learns how much to look at a square for its place relative
    to the own one, such as "one up". That matters most in this game, and would be hard
    to learn from the features.
    """

    def __init__(self, rules: RulesPreset, channels: int) -> None:
        super().__init__()
        self.query_key_value = nn.Linear(channels, 3 * channels, bias=False)
        self.output = nn.Linear(channels, channels, bias=False)
        # So that the block changes nothing at first, which makes training steadier.
        nn.init.zeros_(self.output.weight)

        steps = _steps_between_squares(rules)
        self.place_weights = nn.Parameter(torch.zeros(ATTENTION_HEADS, int(steps.max()) + 1))
        self.register_buffer("steps", steps, persistent=False)
        self.steps: Tensor

    def forward(self, tokens: Tensor) -> Tensor:
        # Three tensors of shape (batch, heads, 25, channels / heads).
        query, key, value = (
            part.unflatten(2, (ATTENTION_HEADS, -1)).transpose(1, 2)
            for part in self.query_key_value(tokens).chunk(3, dim=2)
        )
        # PyTorch adds the weights for the places to how well each query fits each key,
        # before a softmax turns the sums into shares.
        average = functional.scaled_dot_product_attention(
            query, key, value, attn_mask=self.place_weights[:, self.steps]
        )
        output: Tensor = self.output(average.transpose(1, 2).flatten(2))
        return output


def _steps_between_squares(rules: RulesPreset) -> Tensor:
    """Numbers the steps that lead from one square to another.

    Returns a table of shape (25, 25), with the number of the step from the square of the
    row to the square of the column. Equal steps have the same number: a1 to c2 and b2 to
    d3 are both one up and two right. On the Donuts board, where one down from a1 is a5,
    four up is the same step as one down.
    """
    squares = torch.arange(SQUARE_COUNT)
    row, column = squares // BOARD_SIZE, squares % BOARD_SIZE
    up = row[None, :] - row[:, None]
    right = column[None, :] - column[:, None]
    if rules is RulesPreset.DONUTS:
        return up % BOARD_SIZE * BOARD_SIZE + right % BOARD_SIZE
    # From -4 to 4 in both directions.
    most = BOARD_SIZE - 1
    return (up + most) * (2 * most + 1) + right + most


class _GatedLayer(nn.Module):
    """Works on each square by itself, with one set of features scaling another.

    This is the SwiGLU of recent transformers.
    """

    def __init__(self, channels: int) -> None:
        super().__init__()
        # The usual size, which has about as many weights as the older design without a
        # gate and four times the channels.
        hidden = 8 * channels // 3
        self.gate = nn.Linear(channels, hidden, bias=False)
        self.features = nn.Linear(channels, hidden, bias=False)
        self.output = nn.Linear(hidden, channels, bias=False)
        nn.init.zeros_(self.output.weight)

    def forward(self, tokens: Tensor) -> Tensor:
        output: Tensor = self.output(functional.silu(self.gate(tokens)) * self.features(tokens))
        return output
