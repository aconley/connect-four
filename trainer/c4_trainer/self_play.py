"""Lets a net play against itself, and keeps the positions for it to learn from.

Rust plays the games, as `crates/c4-alphazero/src/self_play.rs` explains. This runs the
net for it, and saves the positions of a round in a file.
"""

from dataclasses import dataclass
from pathlib import Path
from typing import Literal, Self

import numpy as np
import numpy.typing as npt
from c4_rust import play_against_itself
from pydantic import BaseModel, ConfigDict, NonNegativeInt, PositiveInt

from c4_trainer.net import PositionNet
from c4_trainer.net_evaluator import net_evaluator
from c4_trainer.replacing_files import replacing

SearchMethod = Literal["puct", "gumbel"]
"""The kinds of tree search: that of AlphaZero, and Gumbel search."""


class SelfPlaySettings(BaseModel):
    """How a net plays against itself."""

    # Unknown names are errors, so that a misspelled setting is not just ignored.
    model_config = ConfigDict(extra="forbid", frozen=True)

    # How to search for each move, and how many positions to look at.
    method: SearchMethod = "puct"
    simulations: PositiveInt = 100
    # How many games to play in each round.
    games: PositiveInt = 1000
    # Each game starts with up to this many random moves, so that the net sees many openings.
    most_random_moves: NonNegativeInt = 8
    # How many games to play at the same time, which decides how many positions the net
    # judges at once. A graphics card needs many to be fast.
    parallel_games: PositiveInt = 1000


@dataclass(frozen=True)
class Examples:
    """Positions, and what the net should say about them.

    `save` writes them as an archive of NumPy arrays with the names and types below.
    """

    planes: npt.NDArray[np.uint8]
    """What the net sees: ones and zeros of shape (positions, 3, 6, 7)."""
    policy: npt.NDArray[np.float32]
    """The probability that the search gave each move: shape (positions, 7)."""
    result: npt.NDArray[np.uint8]
    """How the game ended for the player to move: shape (positions,). A win is 0, a draw
    1 and a loss 2, in the order of the net's answer."""

    def __len__(self) -> int:
        """The number of positions."""
        return len(self.result)

    def save(self, path: Path) -> None:
        """Writes them to `path`, which has to end in `.npz`."""
        with replacing(path) as temporary:
            np.savez_compressed(
                temporary, planes=self.planes, policy=self.policy, result=self.result
            )

    @classmethod
    def load(cls, path: Path) -> Self:
        """Reads what `save` wrote."""
        with np.load(path) as arrays:
            return cls(arrays["planes"], arrays["policy"], arrays["result"])


def self_play(net: PositionNet, settings: SelfPlaySettings, seed: int) -> Examples:
    """Lets `net` play a round of games, and returns the positions in them."""
    with net_evaluator(net) as evaluate:
        played = play_against_itself(
            evaluate,
            method=settings.method,
            simulations=settings.simulations,
            num_games=settings.games,
            most_random_moves=settings.most_random_moves,
            num_parallel_games=settings.parallel_games,
            seed=seed,
        )
    return Examples(played.planes.astype(np.uint8), played.policy, played.result.astype(np.uint8))
