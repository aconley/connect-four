"""The settings of a training run, read from a TOML file.

Each experiment has its own file in `configs/`. A file only has to name the settings
that differ from the defaults below.
"""

import argparse
import tomllib
from pathlib import Path
from typing import Annotated

import torch
from pydantic import Field

from c4_trainer.command_line import file_argument
from c4_trainer.convolutional_net import ConvolutionalNetSettings
from c4_trainer.net import PositionNet
from c4_trainer.self_play import SelfPlaySettings
from c4_trainer.strict_settings import StrictSettings
from c4_trainer.training import TrainingSettings
from c4_trainer.transformer_net import TransformerNetSettings

# The settings of any design of the net, told apart by `design`. A file that has a `[net]`
# section has to name it, because the other settings mean something else in each design.
AnyNetSettings = Annotated[
    ConvolutionalNetSettings | TransformerNetSettings, Field(discriminator="design")
]


class Config(StrictSettings):
    """The settings of a run."""

    # What the net is made of.
    net: AnyNetSettings = ConvolutionalNetSettings()

    # How it plays against itself, and how it learns from the games.
    self_play: SelfPlaySettings = SelfPlaySettings()
    training: TrainingSettings = TrainingSettings()

    # Picks the random choices, such as the weights of a new net.
    seed: int = Field(default=0, ge=0)

    def create_net(self) -> PositionNet:
        """The net at the start of a run: random weights that `seed` decides."""
        torch.manual_seed(self.seed)
        return self.net.create_net()


def read_config(file: Path) -> Config:
    """Reads and checks a TOML file."""
    with file.open("rb") as toml:
        return Config.model_validate(tomllib.load(toml))


# `_ActionsContainer` is what parsers and their groups of options have in common.
def add_config_option(parser: argparse._ActionsContainer) -> None:
    """Adds `--config FILE` to a command line, or to a group of its options.

    `args.config` is then the `Config` in the file, or the defaults without the option.
    """
    parser.add_argument(
        "--config",
        type=file_argument(read_config),
        default=Config(),
        metavar="FILE",
        help="the settings, in TOML; the defaults without it",
    )
