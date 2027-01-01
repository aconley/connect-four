"""Writes a net to an ONNX file, for the Rust programs to run.

ONNX is a common file format for neural nets. The file holds the weights and the
steps of the calculation, so the Rust side needs to know nothing about how the net
is built. It has:

- the input `planes`, of shape (batch, 3, 6, 7), for a batch of any size;
- the output `policy`, of shape (batch, 7): logits, because only the reader knows
  which columns are full and has to be part of the softmax;
- the output `result`, of shape (batch, 3): the probabilities of a win, a draw and
  a loss for the player to move.

Run `python -m c4_trainer.export --help` to export a saved net, or one with random
weights, which is enough to try out the programs that use one.
"""

import argparse
import logging
from pathlib import Path

import onnx_ir
import torch
from c4_rust import COLUMNS, INPUT_PLANES, ROWS
from onnx_ir.passes.common import ClearMetadataAndDocStringPass
from torch import Tensor, nn

from c4_trainer.net import PositionNet
from c4_trainer.saved_net import add_net_options, chosen_net

# At every export, it warns that it can't handle nets that use `torchvision`, a package
# that we neither use nor install. Its errors still show.
logging.getLogger("torch.onnx._internal.exporter._registration").setLevel(logging.ERROR)


class _PlayingNet(nn.Module):
    """A net as it is needed to play."""

    def __init__(self, net: PositionNet) -> None:
        super().__init__()
        self.net = net

    def forward(self, planes: Tensor) -> tuple[Tensor, Tensor]:
        output = self.net(planes)
        return output.policy, output.result.softmax(dim=1)


def export_net(net: PositionNet, path: Path) -> None:
    """Writes `net` to `path`, replacing the file if it exists."""
    with net.playing():
        # The wrapper has a mode of its own, which the exporter looks at.
        playing_net = _PlayingNet(net).eval()
        # The exporter runs the net once on an example, which must not be a batch of one
        # for it to accept other sizes.
        example = torch.zeros(2, INPUT_PLANES, ROWS, COLUMNS)
        program = torch.onnx.export(
            playing_net,
            (example.to(net.device),),
            input_names=["planes"],
            output_names=["policy", "result"],
            dynamic_shapes=({0: torch.export.Dim("batch")},),
            dynamo=True,
            verbose=False,
        )
    assert program is not None
    # PyTorch notes for each step where in our code it comes from, with the full paths of the
    # files on this computer. They would tell everyone who gets the net the user's name.
    ClearMetadataAndDocStringPass()(program.model)
    onnx_ir.save(program.model, path)


def main() -> None:
    """Exports a random or a saved net."""
    parser = argparse.ArgumentParser(
        description="Write a net with random weights, or a saved one, to an ONNX file."
    )
    add_net_options(parser)
    parser.add_argument("path", type=Path, help="the file to write")
    args = parser.parse_args()
    export_net(chosen_net(args), args.path)


if __name__ == "__main__":
    main()
