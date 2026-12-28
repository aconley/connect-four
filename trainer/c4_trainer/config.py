"""The settings of a training run, read from a TOML file.

Each experiment has its own file in `configs/`. A file only has to name the settings
that differ from the defaults below, except for the variant.
"""

import tomllib
from enum import StrEnum
from pathlib import Path
from typing import Self

from pydantic import (
    BaseModel,
    ConfigDict,
    Field,
    NonNegativeFloat,
    PositiveFloat,
    PositiveInt,
    model_validator,
)

from c4_trainer.convolutional_net import ATTENTION_HEADS, RulesPreset, TrunkDesign


class Teacher(StrEnum):
    """Where the moves and results that a net learns from come from."""

    # The net's own searches and games, as in AlphaZero.
    SELF_PLAY = "self-play"
    # The exact solution of the game, to compare with.
    PERFECT_PLAY = "perfect-play"


class Config(BaseModel):
    """The settings of a run."""

    # Unknown names are errors, so that a misspelled setting is not just ignored.
    model_config = ConfigDict(extra="forbid", frozen=True)

    # The variant to learn.
    rules: RulesPreset

    # What the net learns from.
    teacher: Teacher = Teacher.SELF_PLAY

    # What the net is made of.
    design: TrunkDesign = TrunkDesign.CONVOLUTIONAL
    # The size of the net: how many features it keeps for each square, and how many
    # residual blocks it has.
    channels: PositiveInt = 32
    blocks: PositiveInt = 4

    # How many games to play in each round.
    games: PositiveInt = 500
    # Only for self-play: how many of them to play at the same time, which decides how many
    # positions the net judges at once. A graphics card needs many to be fast.
    parallel_games: PositiveInt = 128
    # Only for self-play: how many positions to look at for each move.
    simulations: PositiveInt = 100
    # Only for perfect play: the chance that a move is random instead of perfect. Without
    # any, the net would never see what follows a mistake.
    random_moves: float = Field(default=1.0, ge=0, le=1)
    # How far the komi of a game may be from 2, up or down. No margin is over 25.
    komi_spread: int = Field(default=4, ge=0, le=25)

    # How many rounds of games to learn from: the latest ones.
    window: PositiveInt = 10
    # How often to train on each position, on average.
    uses: PositiveInt = 8
    # How many positions to train on in each step.
    batch_size: PositiveInt = 256
    learning_rate: PositiveFloat = 1e-3
    # How much it counts to predict the final margin, and the owner of each square.
    # The moves and the result count 1 each.
    score_weight: NonNegativeFloat = 0.3
    ownership_weight: NonNegativeFloat = 0.3

    # Picks the random choices.
    seed: int = Field(default=0, ge=0)

    @model_validator(mode="after")
    def _check_attention_heads(self) -> Self:
        if self.design is TrunkDesign.TRANSFORMER and self.channels % ATTENTION_HEADS != 0:
            raise ValueError(
                f"the channels of a transformer must be a multiple of {ATTENTION_HEADS}"
            )
        return self


def read_config(file: Path) -> Config:
    """Reads and checks a TOML file."""
    with file.open("rb") as toml:
        return Config.model_validate(tomllib.load(toml))
