import pytest
import torch

from c4_trainer.convolutional_net import ConvolutionalNet


def test_answers_have_a_policy_per_column_and_three_results() -> None:
    net = ConvolutionalNet(channels=8, blocks=2)
    output = net(torch.zeros(5, 3, 6, 7))
    assert output.policy.shape == (5, 7)
    assert output.result.shape == (5, 3)


@pytest.mark.parametrize(
    ("column", "changed"), [(0, [0, 1]), (3, [2, 3, 4]), (5, [4, 5, 6]), (6, [5, 6])]
)
def test_without_blocks_a_cell_changes_the_policy_of_its_column_and_the_neighbors(
    column: int, changed: list[int]
) -> None:
    torch.manual_seed(1)
    net = ConvolutionalNet(channels=8, blocks=0).eval()
    planes = torch.zeros(2, 3, 6, 7)
    planes[1, 0, 2, column] = 1
    with torch.no_grad():
        policy = net(planes).policy
    assert (policy[0] != policy[1]).nonzero().flatten().tolist() == changed


def test_the_result_depends_on_every_cell() -> None:
    torch.manual_seed(1)
    net = ConvolutionalNet(channels=8, blocks=0).eval()
    # An empty board, followed by a board with one piece for each of the 42 cells.
    planes = torch.zeros(43, 3, 6, 7)
    planes[1:, 0] = torch.eye(42).reshape(42, 6, 7)
    with torch.no_grad():
        result = net(planes).result
    assert (result[1:] != result[0]).any(dim=1).all()
