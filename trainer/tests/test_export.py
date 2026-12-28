import itertools
from pathlib import Path

import numpy as np
import onnxruntime
import pytest
import torch

from c4_trainer.export import export_net
from c4_trainer.convolutional_net import BoardNet, RulesPreset, TrunkDesign
from tests.weights import fill_empty_weights


@pytest.fixture(scope="module", params=itertools.product(RulesPreset, TrunkDesign), ids="-".join)
def exported(
    request: pytest.FixtureRequest, tmp_path_factory: pytest.TempPathFactory
) -> tuple[BoardNet, onnxruntime.InferenceSession]:
    """A net in training, and the same net read back from its file."""
    torch.manual_seed(1)
    rules, design = request.param
    net = BoardNet(rules, channels=8, blocks=2, design=design)
    fill_empty_weights(net)
    # In training, batch normalization also remembers averages, and uses them to play.
    net(torch.randn(16, 5, 5, 5))
    path: Path = tmp_path_factory.mktemp("net") / "net.onnx"
    export_net(net, path)
    session = onnxruntime.InferenceSession(path, providers=["CPUExecutionProvider"])
    return net, session


@pytest.mark.parametrize("batch", [1, 2, 33])
def test_exported_net_gives_the_same_answers(
    exported: tuple[BoardNet, onnxruntime.InferenceSession], batch: int
) -> None:
    net, session = exported
    planes = torch.randn(batch, 5, 5, 5)
    policy, result = session.run(["policy", "result"], {"planes": planes.numpy()})
    net.eval()
    with torch.no_grad():
        expected = net(planes)
    np.testing.assert_allclose(policy, expected.policy.numpy(), atol=1e-5)
    np.testing.assert_allclose(result, expected.result.softmax(dim=1).numpy(), atol=1e-5)


def test_exported_net_names_its_rules(
    exported: tuple[BoardNet, onnxruntime.InferenceSession],
) -> None:
    net, session = exported
    assert session.get_modelmeta().custom_metadata_map["rules"] == net.rules.value


def test_exporting_leaves_the_net_in_training(tmp_path: Path) -> None:
    net = BoardNet(RulesPreset.SQUARES, channels=8, blocks=1)
    export_net(net, tmp_path / "net.onnx")
    assert all(module.training for module in net.modules())
