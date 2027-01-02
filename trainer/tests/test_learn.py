import json
import sys
from pathlib import Path

import pytest
import torch

from c4_trainer.config import Config
from c4_trainer.convolutional_net import ConvolutionalNetSettings
from c4_trainer.learn import learn, main
from c4_trainer.saved_net import load_net
from c4_trainer.self_play import SelfPlaySettings
from c4_trainer.training import TrainingSettings

CONFIG = Config(
    net=ConvolutionalNetSettings(channels=8, blocks=1),
    self_play=SelfPlaySettings(simulations=2, games=4, parallel_games=4),
    training=TrainingSettings(window=2, uses=1, batch_size=32),
)


def _weights(folder: Path, after_round: int) -> list[torch.Tensor]:
    return list(load_net(folder / "nets" / f"{after_round:04}.pt").state_dict().values())


def _trained_weights(folder: Path, after_round: int) -> torch.Tensor:
    """All weights that training changes, in one row."""
    net = load_net(folder / "nets" / f"{after_round:04}.pt")
    return torch.nn.utils.parameters_to_vector(net.parameters()).detach()


def _log(folder: Path) -> list[dict[str, object]]:
    return [json.loads(line) for line in (folder / "log.jsonl").read_text().splitlines()]


def test_an_interrupted_run_ends_like_one_without_interruption(tmp_path: Path) -> None:
    whole, parts = tmp_path / "whole", tmp_path / "parts"
    learn(whole, CONFIG, rounds=3, device="cpu")
    learn(parts, CONFIG, rounds=2, device="cpu")
    # As if the third round had been stopped after its line in the log, while it was writing
    # the checkpoint.
    with (parts / "log.jsonl").open("a") as log:
        log.write('{"round": 3}\n')
    (parts / "unfinished-checkpoint.pt").write_bytes(b"half")
    learn(parts, CONFIG, rounds=3, device="cpu")

    assert [entry["round"] for entry in _log(parts)] == [1, 2, 3]
    # The times differ, but not what the net learned.
    for name in ("positions", "losses", "grades"):
        assert [entry[name] for entry in _log(parts)] == [entry[name] for entry in _log(whole)]
    for one, other in zip(_weights(parts, 3), _weights(whole, 3), strict=True):
        assert torch.equal(one, other)


def test_every_round_changes_the_net(tmp_path: Path) -> None:
    learn(tmp_path, CONFIG, rounds=2, device="cpu")
    nets = [_weights(tmp_path, after_round) for after_round in range(3)]
    for before, after in zip(nets, nets[1:], strict=False):
        assert not all(torch.equal(*pair) for pair in zip(before, after, strict=True))


def test_a_lower_learning_rate_changes_the_net_less(tmp_path: Path) -> None:
    training = TrainingSettings(window=2, uses=1, batch_size=32, lower_rate_after=(1,))
    learn(tmp_path / "same", CONFIG, rounds=2, device="cpu")
    lowered = CONFIG.model_copy(update={"training": training})
    learn(tmp_path / "lowered", lowered, rounds=2, device="cpu")

    def change(folder: Path, this_round: int) -> float:
        before, after = (
            _trained_weights(folder, this_round - 1),
            _trained_weights(folder, this_round),
        )
        return float((after - before).abs().sum())

    assert change(tmp_path / "lowered", 1) == change(tmp_path / "same", 1)
    assert change(tmp_path / "lowered", 2) < 0.3 * change(tmp_path / "same", 2)


def test_a_run_with_enough_rounds_does_nothing_more(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    learn(tmp_path, CONFIG, rounds=1, device="cpu")
    learn(tmp_path, CONFIG, rounds=1, device="cpu")
    assert len(_log(tmp_path)) == 1
    assert "has had 1 rounds already" in capsys.readouterr().out


def test_a_run_does_not_go_on_with_other_settings(tmp_path: Path) -> None:
    learn(tmp_path, CONFIG, rounds=1, device="cpu")
    with pytest.raises(SystemExit, match="other settings"):
        learn(tmp_path, CONFIG.model_copy(update={"seed": 1}), rounds=2, device="cpu")


def test_the_command_runs_a_round(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    # The settings of `CONFIG`.
    config = tmp_path / "tiny.toml"
    config.write_text(
        '[net]\ndesign = "convolutional"\nchannels = 8\nblocks = 1\n'
        "[self_play]\nsimulations = 2\ngames = 4\nparallel_games = 4\n"
        "[training]\nwindow = 2\nuses = 1\nbatch_size = 32\n"
    )
    run = tmp_path / "run"
    argv = ["learn", str(run), f"--config={config}", "--rounds=1", "--device=cpu"]
    monkeypatch.setattr(sys, "argv", argv)
    main()
    assert [entry["round"] for entry in _log(run)] == [1]
    assert Config.model_validate_json((run / "config.json").read_text()) == CONFIG
