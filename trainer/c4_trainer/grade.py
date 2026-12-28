"""Measures how good the moves of a net are by itself, without a search.

The positions are those of `c4-referee grade`, and so is the table. Run
`python -m c4_trainer.grade --help` to grade a net with random weights.
"""

import argparse

import torch
from c4_rust import GradedPositions, Grades

from c4_trainer.config import add_config_option
from c4_trainer.net import PositionNet


def grade_net(net: PositionNet, positions: GradedPositions) -> Grades:
    """Grades the move that the net's policy likes best in each of the `positions`."""
    was_training = net.training
    # Batch normalization works differently in training.
    net.eval()
    planes = torch.from_numpy(positions.net_inputs()).to(next(net.parameters()).device)
    with torch.no_grad():
        policy = net(planes).policy
    net.train(was_training)
    return positions.grade(policy.numpy(force=True))


def main() -> None:
    """Grades a net with random weights, and prints how it did."""
    parser = argparse.ArgumentParser(description="Grade the moves of a net with random weights.")
    add_config_option(parser)
    parser.add_argument("--device", choices=["cpu", "mps", "cuda"], default="cpu")
    args = parser.parse_args()
    net = args.config.create_net().to(args.device)
    grades = grade_net(net, GradedPositions())

    stages = grades.without_mistake_by_stage
    header = ["net", "no mistake", *stages, "exact"]
    shares = [grades.without_mistake, *stages.values(), grades.exact]
    row = [args.config.net.design, *(f"{share:.1%}" for share in shares)]
    widths = [max(len(title), len(cell)) for title, cell in zip(header, row, strict=True)]
    for line in (header, row):
        name = line[0].ljust(widths[0])
        numbers = (cell.rjust(width) for cell, width in zip(line[1:], widths[1:], strict=True))
        print("  ".join([name, *numbers]))


if __name__ == "__main__":
    main()
