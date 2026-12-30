"""The two outputs, called heads, that every design so far has in common.

The main part of a net, the trunk, turns a position into features of each cell. The heads
read the policy and the result off those features, which have the shape
(batch, channels, 6, 7).
"""

from c4_rust import COLUMNS, ROWS
from torch import nn

from c4_trainer.net import RESULTS


def policy_head(channels: int) -> nn.Sequential:
    """Gives the policy, of shape (batch, 7), from features with `channels` channels."""
    # One filter that covers a whole column. It has the same weights for every column, so
    # what it learns about one column helps in the others. The features already know where
    # on the board they are.
    return nn.Sequential(nn.Conv2d(channels, 1, kernel_size=(ROWS, 1)), nn.Flatten())


def result_head(channels: int) -> nn.Sequential:
    """Gives the result, of shape (batch, 3), from features with `channels` channels."""
    # The result depends on the whole board, so this has layers that see all of it.
    return nn.Sequential(
        nn.Flatten(),
        nn.Linear(channels * ROWS * COLUMNS, channels),
        nn.SiLU(),
        nn.Linear(channels, RESULTS),
    )
