"""Writes a net to an ONNX file, for the Rust programs to run.

ONNX is a common file format for neural nets. The file holds the weights and the
steps of the calculation, so the Rust side needs to know nothing about how the net
is built. It has:

- the input `planes`, of shape (batch, 5, 5, 5), for a batch of any size;
- the output `policy`, of shape (batch, 25): logits, because only the reader knows
  which placements are legal and has to be part of the softmax;
- the output `result`, of shape (batch, 3): the probabilities of a win, a draw and
  a loss for the player to move;
- the metadata entry `rules`, `squares` or `donuts`, so that a net can't be used
  for the wrong variant by mistake.

Run `python -m c4_trainer.export --help` to export a net of the default size with random
weights, which is enough to try out the programs that use one.
"""

import argparse
import logging
from pathlib import Path

import torch
from torch import Tensor, nn

from c4_trainer.config import Config
from c4_trainer.convolutional_net import BOARD_SIZE, INPUT_PLANES, BoardNet, RulesPreset

# At every export, it warns that it can't handle nets that use `torchvision`, a package
# that we neither use nor install. Its errors still show.
logging.getLogger("torch.onnx._internal.exporter._registration").setLevel(logging.ERROR)


class _PlayingNet(nn.Module):
    """The part of a net that is needed to play."""

    def __init__(self, net: BoardNet) -> None:
        super().__init__()
        self.net = net

    def forward(self, planes: Tensor) -> tuple[Tensor, Tensor]:
        output = self.net(planes)
        return output.policy, output.result.softmax(dim=1)


def export_net(net: BoardNet, path: Path) -> None:
    """Writes `net` to `path`, replacing the file if it exists."""
    was_training = net.training
    # Batch normalization works differently in training.
    playing_net = _PlayingNet(net).eval()
    # The exporter runs the net once on an example, which must not be a batch of one
    # for it to accept other sizes.
    example = torch.zeros(2, INPUT_PLANES, BOARD_SIZE, BOARD_SIZE)
    program = torch.onnx.export(
        playing_net,
        (example.to(net.input_scale.device),),
        input_names=["planes"],
        output_names=["policy", "result"],
        dynamic_shapes=({0: torch.export.Dim("batch")},),
        dynamo=True,
        verbose=False,
    )
    net.train(was_training)
    assert program is not None
    program.model.metadata_props["rules"] = net.rules.value
    program.save(path, external_data=False)


def main() -> None:
    """Exports a net with random weights."""
    parser = argparse.ArgumentParser(description="Write a net with random weights to an ONNX file.")
    parser.add_argument(
        "--rules", type=RulesPreset, choices=list(RulesPreset), default=RulesPreset.SQUARES
    )
    parser.add_argument("--seed", type=int, default=0, help="picks the random weights")
    parser.add_argument("path", type=Path, help="the file to write")
    args = parser.parse_args()
    torch.manual_seed(args.seed)
    config = Config(rules=args.rules)
    export_net(BoardNet(config.rules, config.channels, config.blocks), args.path)


if __name__ == "__main__":
    main()
