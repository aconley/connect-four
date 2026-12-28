import sys
from pathlib import Path

import numpy as np
import pytest
import torch
from c4_rust import GradedPositions
from torch import Tensor, nn

from c4_trainer.grade import grade_net, main
from c4_trainer.net import NetOutput, PositionNet

CENTER_FIRST = [0.0, 1.0, 2.0, 3.0, 2.0, 1.0, 0.0]


class CenterNet(PositionNet):
    """Likes the columns near the center best, whatever the position."""

    def __init__(self) -> None:
        super().__init__()
        self.scores = nn.Parameter(torch.tensor(CENTER_FIRST))

    def forward(self, planes: Tensor) -> NetOutput:
        batch = len(planes)
        return NetOutput(policy=self.scores.expand(batch, 7), result=torch.zeros(batch, 3))


@pytest.fixture(scope="module")
def positions() -> GradedPositions:
    return GradedPositions()


def test_a_net_is_graded_by_its_policy(positions: GradedPositions) -> None:
    grades = grade_net(CenterNet(), positions)
    scores = np.tile(np.array(CENTER_FIRST, dtype=np.float32), (len(positions.net_inputs()), 1))
    expected = positions.grade(scores)
    assert grades.without_mistake == expected.without_mistake
    assert grades.without_mistake_by_stage == expected.without_mistake_by_stage
    assert grades.exact == expected.exact


@pytest.mark.parametrize("training", [True, False])
def test_grading_leaves_the_training_mode(training: bool, positions: GradedPositions) -> None:
    net = CenterNet().train(training)
    grade_net(net, positions)
    assert net.training is training


def test_the_command_prints_a_header_and_a_row(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    config = tmp_path / "tiny.toml"
    config.write_text("[net]\nchannels = 8\nblocks = 1\n")
    monkeypatch.setattr(sys, "argv", ["grade", "--config", str(config)])
    main()
    header, row = capsys.readouterr().out.splitlines()
    # "no mistake" and the names of the stages have spaces in them, so split on the
    # gaps between columns.
    titles = [title.strip() for title in header.split("  ") if title]
    assert titles == ["net", "no mistake", "4 to 15", "16 to 27", "28 to 39", "exact"]
    cells = row.split()
    assert len(cells) == len(titles)
    assert cells[0] == "convolutional"
