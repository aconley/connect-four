"""Prepares the test of the Rust code that runs nets, `crates/c4-net-player/tests/`.

It writes a net with random weights to the ONNX file named on the command line, and prints
as JSON how PyTorch judges the graded positions with it. Run
`python -m tests.judge_graded_positions net.onnx`.
"""

import json
import sys
from pathlib import Path

import torch
from c4_rust import GradedPositions

from c4_trainer.convolutional_net import ConvolutionalNet
from c4_trainer.export import export_net
from c4_trainer.net_evaluator import net_evaluator


def main() -> None:
    """Writes the net and prints the judgments."""
    torch.manual_seed(1)
    net = ConvolutionalNet(channels=8, blocks=2)
    export_net(net, Path(sys.argv[1]))
    with net_evaluator(net) as evaluate:
        policy, value = evaluate(GradedPositions().net_inputs())
    print(json.dumps({"policy": policy.tolist(), "value": value.tolist()}))


if __name__ == "__main__":
    main()
