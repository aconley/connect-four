"""Parts of command lines that several of our programs have."""

import argparse
from collections.abc import Callable
from pathlib import Path


def file_argument[T](read: Callable[[Path], T]) -> Callable[[str], T]:
    """For the `type` of an `argparse` option that names a file, which `read` reads.

    An `OSError` or a `ValueError` of `read` is then an error of the command line.
    """

    def read_argument(file: str) -> T:
        """What `read` makes of the file."""
        try:
            return read(Path(file))
        # `argparse` shows only errors of its own type nicely.
        except (OSError, ValueError) as error:
            raise argparse.ArgumentTypeError(f"cannot use {file}: {error}") from None

    return read_argument


def add_device_option(parser: argparse.ArgumentParser) -> None:
    """Adds `--device` to a command line: what to run the net on."""
    parser.add_argument(
        "--device",
        choices=["cpu", "mps", "cuda"],
        default="cpu",
        help="what to run the net on (default: %(default)s)",
    )
