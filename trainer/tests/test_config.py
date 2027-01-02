import argparse
from pathlib import Path

import pytest
import torch
from pydantic import ValidationError

from c4_trainer.config import AnyNetSettings, Config, add_config_option, read_config
from c4_trainer.convolutional_net import ConvolutionalNetSettings
from c4_trainer.transformer_net import TransformerNetSettings

CONFIGS = Path(__file__).parents[1] / "configs"


@pytest.mark.parametrize("file", sorted(CONFIGS.glob("*.toml")), ids=lambda file: file.stem)
def test_every_config_in_the_repository_is_valid(file: Path) -> None:
    read_config(file)


def test_settings_that_a_file_leaves_out_have_their_defaults(tmp_path: Path) -> None:
    file = tmp_path / "small.toml"
    file.write_text('[net]\ndesign = "convolutional"\nchannels = 16\n')
    assert read_config(file) == Config(net=ConvolutionalNetSettings(channels=16))


@pytest.mark.parametrize(
    ("text", "setting"),
    [
        ("sed = 1", "sed"),
        ("seed = -1", "seed"),
        ('seed = "a"', "seed"),
        ('[net]\ndesign = "convolutional"\nchanels = 16', "chanels"),
        ('[net]\ndesign = "convolutional"\nchannels = 0', "channels"),
        ('[net]\ndesign = "convolutional"\nblocks = 0', "blocks"),
        ("net = 3", "net"),
        ("[net]\nchannels = 16", "design"),
        ('[net]\ndesign = "transformer"\nchannels = 0', "channels"),
        ('[net]\ndesign = "transformer"\nchannels = 30', "multiple of 4"),
    ],
)
def test_misspelled_and_impossible_settings_are_refused(
    text: str, setting: str, tmp_path: Path
) -> None:
    file = tmp_path / "wrong.toml"
    file.write_text(f"{text}\n")
    with pytest.raises(ValidationError, match=setting):
        read_config(file)


def test_an_unknown_design_is_refused(tmp_path: Path) -> None:
    file = tmp_path / "wrong.toml"
    file.write_text('[net]\ndesign = "transfomer"\n')
    with pytest.raises(ValidationError, match="design"):
        read_config(file)


def test_a_file_can_choose_a_transformer(tmp_path: Path) -> None:
    file = tmp_path / "transformer.toml"
    file.write_text('[net]\ndesign = "transformer"\nblocks = 2\n')
    assert read_config(file) == Config(net=TransformerNetSettings(blocks=2))


@pytest.mark.parametrize(
    "net",
    [ConvolutionalNetSettings(channels=16, blocks=2), TransformerNetSettings(channels=16)],
)
def test_a_saved_config_can_be_read_back(net: AnyNetSettings) -> None:
    config = Config(net=net, seed=3)
    assert Config.model_validate_json(config.model_dump_json()) == config


def _weights(seed: int) -> list[torch.Tensor]:
    config = Config(net=ConvolutionalNetSettings(channels=8, blocks=1), seed=seed)
    return list(config.create_net().state_dict().values())


def test_nets_from_the_same_seed_are_equal() -> None:
    assert all(map(torch.equal, _weights(1), _weights(1)))


def test_nets_from_different_seeds_differ() -> None:
    assert not all(map(torch.equal, _weights(1), _weights(2)))


@pytest.mark.parametrize("text", [None, "sed = 1\n"], ids=["missing", "wrong"])
def test_a_config_file_that_cannot_be_used_is_a_clean_error(
    text: str | None, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    file = tmp_path / "wrong.toml"
    if text is not None:
        file.write_text(text)
    parser = argparse.ArgumentParser()
    add_config_option(parser)
    with pytest.raises(SystemExit):
        parser.parse_args(["--config", str(file)])
    assert f"argument --config: cannot use {file}: " in capsys.readouterr().err
