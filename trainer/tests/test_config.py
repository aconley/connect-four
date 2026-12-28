from pathlib import Path

import pytest
import torch
from pydantic import ValidationError

from c4_trainer.config import Config, read_config
from c4_trainer.convolutional_net import ConvolutionalNetSettings

CONFIGS = Path(__file__).parents[1] / "configs"


@pytest.mark.parametrize("file", sorted(CONFIGS.glob("*.toml")), ids=lambda file: file.stem)
def test_every_config_in_the_repository_is_valid(file: Path) -> None:
    read_config(file)


def test_settings_that_a_file_leaves_out_have_their_defaults(tmp_path: Path) -> None:
    file = tmp_path / "small.toml"
    file.write_text("[net]\nchannels = 16\n")
    assert read_config(file) == Config(net=ConvolutionalNetSettings(channels=16))


@pytest.mark.parametrize(
    ("text", "setting"),
    [
        ("sed = 1", "sed"),
        ("seed = -1", "seed"),
        ('seed = "a"', "seed"),
        ("[net]\nchanels = 16", "chanels"),
        ("[net]\nchannels = 0", "channels"),
        ("[net]\nblocks = 0", "blocks"),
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
    file.write_text('[net]\ndesign = "transformer"\n')
    with pytest.raises(ValidationError, match="design"):
        read_config(file)


def test_a_saved_config_can_be_read_back() -> None:
    config = Config(net=ConvolutionalNetSettings(channels=16, blocks=2), seed=3)
    assert Config.model_validate_json(config.model_dump_json()) == config


def _weights(seed: int) -> list[torch.Tensor]:
    config = Config(net=ConvolutionalNetSettings(channels=8, blocks=1), seed=seed)
    return list(config.create_net().state_dict().values())


def test_nets_from_the_same_seed_are_equal() -> None:
    assert all(map(torch.equal, _weights(1), _weights(1)))


def test_nets_from_different_seeds_differ() -> None:
    assert not all(map(torch.equal, _weights(1), _weights(2)))
