import math

import pytest
import torch
from c4_rust import COLUMNS

from c4_trainer.transformer_net import (
    ATTENTION_HEADS,
    CELLS,
    TransformerNet,
    _Attention,
    _step_distances,
    _steps_between_cells,
    _TransformerBlock,
)


def cell(column: int, row: int) -> int:
    """The number of the token of a cell. Both count from zero, the row from the bottom."""
    return row * COLUMNS + column


def net_that_does_something(blocks: int) -> TransformerNet:
    """A net with random weights, also in the layers that start at zero."""
    torch.manual_seed(1)
    net = TransformerNet(channels=8, blocks=blocks).eval()
    with torch.no_grad():
        for weights in net.parameters():
            if not weights.any():
                weights.normal_(std=0.1)
    return net


def test_answers_have_a_policy_per_column_and_three_results() -> None:
    output = TransformerNet(channels=8, blocks=2)(torch.zeros(5, 3, 6, 7))
    assert output.policy.shape == (5, 7)
    assert output.result.shape == (5, 3)


def test_the_policy_of_a_column_reads_the_cells_of_that_column() -> None:
    # Without blocks, no cell knows about the others.
    net = net_that_does_something(blocks=0)
    planes = torch.zeros(2, 3, 6, 7)
    planes[1, 0, 2, 5] = 1
    with torch.no_grad():
        policy = net(planes).policy
    assert (policy[0] != policy[1]).nonzero().flatten().tolist() == [5]


def test_one_block_lets_a_cell_change_the_policy_of_every_column() -> None:
    net = net_that_does_something(blocks=1)
    planes = torch.zeros(2, 3, 6, 7)
    planes[1, 0, 2, 0] = 1
    with torch.no_grad():
        policy = net(planes).policy
    assert (policy[0] != policy[1]).all()


def test_equal_steps_on_the_board_share_a_number() -> None:
    steps = _steps_between_cells()
    # From 5 down to 5 up, and from 6 left to 6 right.
    assert sorted(set(steps.flatten().tolist())) == list(range(11 * 13))
    diagonal = steps[cell(0, 0), cell(1, 1)]
    assert diagonal == steps[cell(5, 4), cell(6, 5)]
    # The way back, and the other diagonal, are different steps.
    assert diagonal != steps[cell(1, 1), cell(0, 0)]
    assert diagonal != steps[cell(1, 0), cell(0, 1)]
    # The first cell of a row doesn't follow the last one of the row below.
    assert steps[cell(6, 0), cell(0, 1)] != steps[cell(0, 0), cell(1, 0)]


def test_the_distance_of_a_step_is_that_of_a_king_in_chess() -> None:
    distances = _step_distances()[_steps_between_cells()]
    assert distances[cell(2, 2), cell(2, 2)] == 0
    assert distances[cell(2, 2), cell(1, 3)] == 1
    assert distances[cell(2, 2), cell(5, 1)] == 3
    assert distances[cell(0, 0), cell(6, 5)] == 6


def test_attention_looks_where_its_step_weights_point() -> None:
    attention = _Attention(channels=4)
    with torch.no_grad():
        # All queries and keys are zero, and the values are the features themselves.
        attention.query_key_value.weight.copy_(torch.cat([torch.zeros(8, 4), torch.eye(4)]))
        attention.output.weight.copy_(torch.eye(4))
        attention.step_weights.zero_()
        one_up = attention.steps[cell(0, 0), cell(0, 1)]
        attention.step_weights[:, one_up] = 100
        tokens = torch.randn(1, CELLS, 4)
        output = attention(tokens)[0]
    torch.testing.assert_close(output[cell(3, 1)], tokens[0, cell(3, 2)])
    # There is nothing above the top row, so its cells look at all cells equally.
    torch.testing.assert_close(output[cell(3, 5)], tokens[0].mean(0))


def test_attention_follows_the_formula() -> None:
    attention = _Attention(channels=8)
    torch.nn.init.eye_(attention.output.weight)
    tokens = torch.randn(3, CELLS, 8)
    query, key, value = (
        part.reshape(3, CELLS, ATTENTION_HEADS, 2).transpose(1, 2)
        for part in attention.query_key_value(tokens).chunk(3, dim=2)
    )
    fit = query @ key.transpose(2, 3) / math.sqrt(2)
    shares = (fit + attention.step_weights[:, attention.steps]).softmax(dim=3)
    expected = (shares @ value).transpose(1, 2).flatten(2)
    torch.testing.assert_close(attention(tokens), expected)


def test_a_net_moves_news_by_the_steps_that_its_attention_looks_at() -> None:
    net = TransformerNet(channels=8, blocks=1).eval()
    (block,) = net.blocks
    assert isinstance(block, _TransformerBlock)
    attention = block.gather[1]
    assert isinstance(attention, _Attention)
    # Every cell sees only its right neighbor.
    with torch.no_grad():
        attention.query_key_value.weight.copy_(torch.cat([torch.zeros(16, 8), torch.eye(8)]))
        attention.output.weight.copy_(torch.eye(8))
        attention.step_weights.zero_()
        attention.step_weights[:, attention.steps[cell(0, 0), cell(1, 0)]] = 1000
        planes = torch.zeros(2, 3, 6, 7)
        planes[1, 0, 2, 4] = 1
        policy = net(planes).policy
    # In the last column, nothing is to the right, so it looks at all cells.
    changed = (policy[0] - policy[1]).abs() > 1e-5
    assert changed.nonzero().flatten().tolist() == [3, 4, 6]


def test_new_attention_looks_more_at_near_cells() -> None:
    torch.manual_seed(1)
    distances = _step_distances()
    weights = torch.cat([_Attention(channels=4).step_weights for _ in range(50)]).mean(0)
    by_distance = [weights[distances == distance].mean().item() for distance in range(7)]
    assert by_distance == sorted(by_distance, reverse=True)


def test_a_block_thinks_about_what_it_gathered() -> None:
    block = _TransformerBlock(8)
    for weights in block.parameters():
        torch.nn.init.normal_(weights)
    tokens = torch.randn(3, CELLS, 8)
    gathered = tokens + block.gather(tokens)
    assert torch.equal(block(tokens), gathered + block.think(gathered))


def test_a_new_block_changes_nothing() -> None:
    tokens = torch.randn(3, CELLS, 8)
    assert torch.equal(_TransformerBlock(8)(tokens), tokens)


@pytest.mark.parametrize("seed", range(3))
def test_all_weights_of_a_new_net_can_learn(seed: int) -> None:
    torch.manual_seed(seed)
    net = TransformerNet(channels=8, blocks=2)
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.01)
    planes = torch.randn(16, 3, 6, 7)
    # The layers that start at zero hide the ones before them in the first step.
    for _ in range(2):
        output = net(planes)
        optimizer.zero_grad()
        (output.policy.square().sum() + output.result.square().sum()).backward()
        optimizer.step()
    assert all(weights.grad is not None and weights.grad.any() for weights in net.parameters())
