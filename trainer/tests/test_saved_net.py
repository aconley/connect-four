import argparse
from collections.abc import Callable
from pathlib import Path

import pytest
import torch

from c4_trainer.config import Config
from c4_trainer.convolutional_net import ConvolutionalNetSettings
from c4_trainer.net import PositionNet
from c4_trainer.saved_net import add_net_options, chosen_net, load_net, save_net

# Not the default size, so that loading has to take it from the file.
CONFIG = Config(net=ConvolutionalNetSettings(channels=8, blocks=1), seed=5)


def _assert_same_answers(net: PositionNet, expected: PositionNet) -> None:
    planes = torch.randn(4, 3, 6, 7)
    with torch.no_grad():
        answers = net.eval()(planes)
        expected_answers = expected.eval()(planes)
    assert torch.equal(answers.policy, expected_answers.policy)
    assert torch.equal(answers.result, expected_answers.result)


@pytest.fixture
def trained() -> PositionNet:
    """A net that differs from a new one with the same settings."""
    net = CONFIG.create_net()
    # In training, batch normalization remembers averages, which must be saved too.
    net(torch.randn(16, 3, 6, 7))
    with torch.no_grad():
        for parameter in net.parameters():
            parameter.add_(0.1)
    return net


def test_a_loaded_net_answers_like_the_saved_one(trained: PositionNet, tmp_path: Path) -> None:
    path = tmp_path / "net.pt"
    save_net(trained, CONFIG, path)
    _assert_same_answers(load_net(path), trained)
    assert list(tmp_path.iterdir()) == [path]


def test_an_interrupted_save_keeps_the_old_file(
    trained: PositionNet, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "net.pt"
    path.write_bytes(b"old")

    def fail(saved: object, file: Path) -> None:
        file.write_bytes(b"half")
        raise KeyboardInterrupt

    monkeypatch.setattr(torch, "save", fail)
    with pytest.raises(KeyboardInterrupt):
        save_net(trained, CONFIG, path)
    assert path.read_bytes() == b"old"


def _parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser()
    add_net_options(parser)
    return parser


def _write_nothing(path: Path) -> None:
    pass


def _write_text(path: Path) -> None:
    path.write_text('[net]\ndesign = "convolutional"\nchannels = 8\n')


def _write_empty(path: Path) -> None:
    path.touch()


def _write_other_data(path: Path) -> None:
    torch.save([1, 2, 3], path)


def _write_weights_of_another_size(path: Path) -> None:
    save_net(Config(net=ConvolutionalNetSettings(channels=4, blocks=1)).create_net(), CONFIG, path)


@pytest.mark.parametrize(
    "write",
    [
        _write_nothing,
        _write_text,
        _write_empty,
        _write_other_data,
        _write_weights_of_another_size,
    ],
)
def test_a_file_that_is_not_a_net_is_a_clean_error(
    write: Callable[[Path], None], tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "net.pt"
    write(path)
    with pytest.raises(SystemExit):
        _parser().parse_args(["--net", str(path)])
    assert f"argument --net: cannot use {path}: " in capsys.readouterr().err


def test_the_command_line_picks_the_saved_net(trained: PositionNet, tmp_path: Path) -> None:
    path = tmp_path / "net.pt"
    save_net(trained, CONFIG, path)
    _assert_same_answers(chosen_net(_parser().parse_args(["--net", str(path)])), trained)


def test_the_command_line_picks_a_random_net_of_the_config(tmp_path: Path) -> None:
    config = tmp_path / "tiny.toml"
    config.write_text('seed = 5\n[net]\ndesign = "convolutional"\nchannels = 8\nblocks = 1\n')
    args = _parser().parse_args(["--config", str(config)])
    _assert_same_answers(chosen_net(args), CONFIG.create_net())


def test_the_command_line_picks_a_random_net_of_the_defaults_without_options() -> None:
    _assert_same_answers(chosen_net(_parser().parse_args([])), Config().create_net())


def test_a_config_and_a_saved_net_cannot_both_be_given(
    trained: PositionNet, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    config = tmp_path / "tiny.toml"
    config.touch()
    path = tmp_path / "net.pt"
    save_net(trained, CONFIG, path)
    with pytest.raises(SystemExit):
        _parser().parse_args([f"--config={config}", f"--net={path}"])
    assert "not allowed with" in capsys.readouterr().err
