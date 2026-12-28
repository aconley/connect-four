from pathlib import Path

import pytest
from pydantic import ValidationError

from c4_trainer.config import Config, Teacher, read_config
from c4_trainer.convolutional_net import RulesPreset, TrunkDesign

CONFIGS = Path(__file__).parents[1] / "configs"


@pytest.mark.parametrize("file", sorted(CONFIGS.glob("*.toml")), ids=lambda file: file.stem)
def test_every_config_in_the_repository_is_valid(file: Path) -> None:
    read_config(file)


def test_settings_that_a_file_leaves_out_have_their_defaults(tmp_path: Path) -> None:
    file = tmp_path / "small.toml"
    file.write_text('rules = "donuts"\nchannels = 16\n')
    assert read_config(file) == Config(rules=RulesPreset.DONUTS, channels=16)


@pytest.mark.parametrize(
    "line", ["chanels = 16", "games = 0", "komi_spread = 26", "random_moves = 1.5", 'seed = "a"']
)
def test_misspelled_and_impossible_settings_are_refused(line: str, tmp_path: Path) -> None:
    file = tmp_path / "wrong.toml"
    file.write_text(f'rules = "donuts"\n{line}\n')
    with pytest.raises(ValidationError, match=line.split()[0]):
        read_config(file)


def test_a_saved_config_can_be_read_back() -> None:
    config = Config(rules=RulesPreset.SQUARES, learning_rate=0.003)
    assert Config.model_validate_json(config.model_dump_json()) == config


def test_an_old_run_without_newer_settings_has_their_defaults() -> None:
    config = Config.model_validate_json('{"rules": "squares", "channels": 64}')
    assert config.design is TrunkDesign.CONVOLUTIONAL
    assert config.teacher is Teacher.SELF_PLAY


def test_transformer_channels_must_divide_among_the_heads(tmp_path: Path) -> None:
    file = tmp_path / "wrong.toml"
    file.write_text('rules = "squares"\ndesign = "transformer"\nchannels = 10\n')
    with pytest.raises(ValidationError, match="multiple of 4"):
        read_config(file)
