"""Saves a net to a file, and reads it back.

The file is written by `torch.save`, and holds a dictionary with two entries:

- `config`: the `Config` of the run that made the net, as JSON-like values;
- `weights`: the net's `state_dict()`.

The config says what the net is made of, so a net can be read without knowing its
settings.
"""

import argparse
from pathlib import Path

import torch

from c4_trainer.config import Config, add_config_option
from c4_trainer.net import PositionNet
from c4_trainer.replacing_files import replacing


def save_net(net: PositionNet, config: Config, path: Path) -> None:
    """Writes `net`, made with `config`, to `path`, replacing the file if it exists."""
    saved = {"config": config.model_dump(mode="json"), "weights": net.state_dict()}
    with replacing(path) as temporary:
        torch.save(saved, temporary)


def load_net(path: Path) -> PositionNet:
    """Reads a net that `save_net` wrote, onto the CPU.

    Raises:
        OSError: The file can't be opened.
        ValueError: The file doesn't hold a net.
    """
    try:
        # `weights_only` keeps the file from running code.
        saved = torch.load(path, weights_only=True, map_location="cpu")
        net = Config.model_validate(saved["config"]).net.create_net()
        net.load_state_dict(saved["weights"])
    except OSError:
        raise
    # A file of another kind can fail in many ways, and PyTorch's messages about them
    # are long and advise turning `weights_only` off.
    except Exception as error:
        raise ValueError("not a saved net") from error
    return net


def add_net_options(parser: argparse.ArgumentParser) -> None:
    """Adds `--config FILE` and `--net FILE` to a command line, of which one can be used.

    `chosen_net` then gives the net.
    """
    group = parser.add_mutually_exclusive_group()
    add_config_option(group)
    group.add_argument(
        "--net",
        type=_net_argument,
        metavar="FILE",
        help="a net that `c4_trainer.learn` saved",
    )


def chosen_net(args: argparse.Namespace) -> PositionNet:
    """The saved net of `--net`, or else a net with random weights, as `--config` says."""
    net: PositionNet | None = args.net
    return net if net is not None else args.config.create_net()


def _net_argument(file: str) -> PositionNet:
    """Reads the file for `argparse`, which shows only errors of its own type nicely."""
    try:
        return load_net(Path(file))
    except (OSError, ValueError) as error:
        raise argparse.ArgumentTypeError(f"cannot use {file}: {error}") from None
