import sys
from pathlib import Path

import numpy as np
import onnxruntime
import pytest
import torch

from c4_trainer.config import AnyNetSettings
from c4_trainer.convolutional_net import ConvolutionalNet, ConvolutionalNetSettings
from c4_trainer.export import export_net, main
from c4_trainer.net import PositionNet
from c4_trainer.transformer_net import TransformerNetSettings


@pytest.fixture(
    scope="module",
    params=[
        ConvolutionalNetSettings(channels=8, blocks=2),
        TransformerNetSettings(channels=8, blocks=2),
    ],
    ids=lambda settings: settings.design,
)
def exported(
    request: pytest.FixtureRequest, tmp_path_factory: pytest.TempPathFactory
) -> tuple[PositionNet, onnxruntime.InferenceSession]:
    """A net in training, and the same net read back from its file."""
    torch.manual_seed(1)
    settings: AnyNetSettings = request.param
    net = settings.create_net()
    # Some layers of a transformer start at zero, and would hide a mistake in the others.
    with torch.no_grad():
        for weights in net.parameters():
            weights.add_(torch.randn_like(weights), alpha=0.1)
    # In training, batch normalization also remembers averages, and uses them to play.
    net(torch.randn(16, 3, 6, 7))
    path: Path = tmp_path_factory.mktemp("net") / "net.onnx"
    export_net(net, path)
    session = onnxruntime.InferenceSession(path, providers=["CPUExecutionProvider"])
    return net, session


@pytest.mark.parametrize("batch", [1, 2, 33])
def test_exported_net_gives_the_same_answers(
    exported: tuple[PositionNet, onnxruntime.InferenceSession], batch: int
) -> None:
    net, session = exported
    planes = torch.randn(batch, 3, 6, 7)
    policy, result = session.run(["policy", "result"], {"planes": planes.numpy()})
    net.eval()
    with torch.no_grad():
        expected = net(planes)
    np.testing.assert_allclose(policy, expected.policy.numpy(), atol=1e-5)
    np.testing.assert_allclose(result, expected.result.softmax(dim=1).numpy(), atol=1e-5)


def test_the_file_does_not_say_where_it_was_made(tmp_path: Path) -> None:
    path = tmp_path / "net.onnx"
    export_net(ConvolutionalNet(channels=8, blocks=1), path)
    contents = path.read_bytes()
    assert str(Path(__file__).parents[1]).encode() not in contents
    assert b".py" not in contents


@pytest.mark.parametrize("training", [True, False])
def test_exporting_leaves_the_training_mode(training: bool, tmp_path: Path) -> None:
    net = ConvolutionalNet(channels=8, blocks=1).train(training)
    export_net(net, tmp_path / "net.onnx")
    assert all(module.training is training for module in net.modules())


def test_the_command_writes_a_file_that_loads(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    config = tmp_path / "tiny.toml"
    config.write_text('[net]\ndesign = "convolutional"\nchannels = 8\nblocks = 1\n')
    path = tmp_path / "net.onnx"
    monkeypatch.setattr(sys, "argv", ["export", str(path), "--config", str(config)])
    main()
    onnxruntime.InferenceSession(path, providers=["CPUExecutionProvider"])
