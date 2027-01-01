"""Measures how good the moves of a net are, by itself and with a tree search.

The positions are those of `c4-referee grade`, and so is the table. Run
`python -m c4_trainer.grade --help` to grade a net with random weights, or a saved one.
"""

import argparse

from c4_rust import GradedPositions, Grades

from c4_trainer.command_line import add_device_option
from c4_trainer.net import PositionNet
from c4_trainer.net_evaluator import net_evaluator
from c4_trainer.saved_net import add_net_options, chosen_net


def grade_net(net: PositionNet, positions: GradedPositions) -> Grades:
    """Grades the move that the net's policy likes best in each of the `positions`."""
    with net_evaluator(net) as evaluate:
        policy, _ = evaluate(positions.net_inputs())
    return positions.grade(policy)


def main() -> None:
    """Grades a random or a saved net, and prints how it did."""
    parser = argparse.ArgumentParser(
        description="Grade the moves of a net with random weights, or of a saved one."
    )
    add_net_options(parser)
    add_device_option(parser)
    parser.add_argument(
        "--simulations",
        type=int,
        metavar="N",
        help="also grade the net with each kind of tree search, which looks at N positions a move",
    )
    args = parser.parse_args()
    net = chosen_net(args).to(args.device)
    positions = GradedPositions()

    grades = {"net alone": grade_net(net, positions)}
    if args.simulations is not None:
        with net_evaluator(net) as evaluate:
            grades["puct"] = positions.grade_search(evaluate, "puct", args.simulations)
            grades["gumbel"] = positions.grade_search(evaluate, "gumbel", args.simulations)
    print_grades(grades)


def print_grades(grades: dict[str, Grades]) -> None:
    """Prints a table with a row for each of `grades`, which have the names of the rows."""
    stages = next(iter(grades.values())).without_mistake_by_stage
    rows = [["", "no mistake", *stages, "exact"]]
    for name, grade in grades.items():
        shares = [grade.without_mistake, *grade.without_mistake_by_stage.values(), grade.exact]
        rows.append([name, *(f"{share:.1%}" for share in shares)])
    widths = [max(map(len, column)) for column in zip(*rows, strict=True)]
    for name, *cells in rows:
        numbers = (cell.rjust(width) for cell, width in zip(cells, widths[1:], strict=True))
        print("  ".join([name.ljust(widths[0]), *numbers]))


if __name__ == "__main__":
    main()
