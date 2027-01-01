"""Teaches a net to play by letting it play against itself, over and over.

Each round has three steps:

1. **Play.** The current net plays games against itself, guided by a tree search, which
   finds better moves than the net alone.
2. **Train.** The net learns from the games of the last few rounds to suggest what the
   search found, and to expect the results that the games had. Older games were played by
   worse nets, so they are left out.
3. **Grade.** The net is measured on positions with known results, alone and with a search.
   That is only for us to see how it does. Nothing learns from this.

Everything about a run is kept in one folder:

- `config.json`: the settings;
- `nets/`: the net after each round; `0000.pt` has random weights;
- `games/`: the positions from each round, starting with `0001.npz`;
- `log.jsonl`: the losses and grades of each round, one line of JSON for each;
- `checkpoint.pt`: what is needed to go on with an interrupted run.

Running the program again on the same folder goes on after the last finished round.
`c4_trainer.config` explains the settings.
"""

import argparse
import dataclasses
import json
import time
from pathlib import Path
from typing import Any

import torch
from c4_rust import GradedPositions, Grades

from c4_trainer.command_line import add_device_option
from c4_trainer.config import Config, add_config_option
from c4_trainer.grade import grade_net
from c4_trainer.graphics_card import compile_if_cuda
from c4_trainer.net_evaluator import net_evaluator
from c4_trainer.replacing_files import replacing
from c4_trainer.saved_net import save_net
from c4_trainer.self_play import Examples, self_play
from c4_trainer.training import Losses, train

GRADED_SIMULATIONS = 100
"""How many simulations the graded search has. This and its method, PUCT, are the same
whatever the settings of the run, so that the grades of different runs can be compared."""


def learn(folder: Path, config: Config, rounds: int, device: str) -> None:
    """Goes on with the run in `folder`, or starts it, until it has had `rounds` rounds."""
    run = _Run(folder, config, device)
    if run.rounds_done >= rounds:
        print(f"{folder} has had {run.rounds_done} rounds already. Raise --rounds for more.")
    while run.rounds_done < rounds:
        run.do_round()


class _Run:
    """A run and everything in its folder."""

    def __init__(self, folder: Path, config: Config, device: str) -> None:
        """Starts the run, or gets ready to go on after its last finished round."""
        self.folder = folder
        self.config = config
        for name in ("nets", "games"):
            (folder / name).mkdir(parents=True, exist_ok=True)
        self._check_config()

        self.net = config.create_net().to(device)
        compile_if_cuda(self.net)
        self.optimizer = torch.optim.AdamW(self.net.parameters(), lr=config.training.learning_rate)
        self.rounds_done = 0
        self.checkpoint = folder / "checkpoint.pt"
        if self.checkpoint.exists():
            self._load_checkpoint()
        else:
            save_net(self.net, config, self._net_file(0))
        self.log = folder / "log.jsonl"
        self._forget_unfinished_round()
        self.graded_positions = GradedPositions()

        window = config.training.window
        first = max(1, self.rounds_done + 1 - window)
        # The games to learn from, the latest last.
        self.latest_games = [
            Examples.load(self._games_file(i)) for i in range(first, self.rounds_done + 1)
        ]

    def do_round(self) -> None:
        """Plays, trains and grades once, as the module documentation explains."""
        this_round = self.rounds_done + 1
        # Different for each round, and for runs with different seeds.
        seed = self.config.seed * 1_000_000 + this_round
        start = time.monotonic()
        games = self_play(self.net, self.config.self_play, seed)
        games.save(self._games_file(this_round))
        played = time.monotonic()
        losses = self._train(games, seed)
        trained = time.monotonic()
        entry = {
            "round": this_round,
            "positions": len(games),
            "losses": dataclasses.asdict(losses),
            "grades": self._grade(),
            "seconds": {
                "play": round(played - start, 1),
                "train": round(trained - played, 1),
                "grade": round(time.monotonic() - trained, 1),
            },
        }
        with self.log.open("a") as log:
            log.write(json.dumps(entry) + "\n")
        _report(entry)
        save_net(self.net, self.config, self._net_file(this_round))
        self.rounds_done = this_round
        self._save_checkpoint()

    def _check_config(self) -> None:
        """Saves the settings of a new run, or checks that an old one had the same."""
        file = self.folder / "config.json"
        if not file.exists():
            with replacing(file) as temporary:
                temporary.write_text(self.config.model_dump_json(indent=2) + "\n")
        elif Config.model_validate_json(file.read_text()) != self.config:
            raise SystemExit(f"{file} has other settings. Use the same ones, or another folder.")

    def _load_checkpoint(self) -> None:
        state = torch.load(self.checkpoint, map_location="cpu", weights_only=True)
        self.net.load_state_dict(state["net"])
        self.optimizer.load_state_dict(state["optimizer"])
        self.rounds_done = state["rounds"]

    def _save_checkpoint(self) -> None:
        state = {
            "net": self.net.state_dict(),
            "optimizer": self.optimizer.state_dict(),
            "rounds": self.rounds_done,
        }
        with replacing(self.checkpoint) as temporary:
            torch.save(state, temporary)

    def _forget_unfinished_round(self) -> None:
        """Drops the line of a round that was interrupted before its checkpoint."""
        if self.log.exists():
            lines = self.log.read_text().splitlines(keepends=True)
            with replacing(self.log) as temporary:
                temporary.write_text("".join(lines[: self.rounds_done]))

    def _train(self, new_games: Examples, seed: int) -> Losses:
        """Trains the net on the games of the last few rounds."""
        settings = self.config.training
        for parameters in self.optimizer.param_groups:
            parameters["lr"] = settings.learning_rate_in(self.rounds_done + 1)
        self.latest_games = [*self.latest_games, new_games][-settings.window :]
        return train(
            self.net,
            self.optimizer,
            self.latest_games,
            steps=max(1, settings.uses * len(new_games) // settings.batch_size),
            batch_size=settings.batch_size,
            seed=seed,
        )

    def _grade(self) -> dict[str, dict[str, Any]]:
        """The grades without and with a search."""
        alone = grade_net(self.net, self.graded_positions)
        with net_evaluator(self.net) as evaluate:
            searching = self.graded_positions.grade_search(evaluate, "puct", GRADED_SIMULATIONS)
        return {"alone": _as_entry(alone), "searching": _as_entry(searching)}

    def _net_file(self, after_round: int) -> Path:
        return self.folder / "nets" / f"{after_round:04}.pt"

    def _games_file(self, in_round: int) -> Path:
        return self.folder / "games" / f"{in_round:04}.npz"


def _as_entry(grades: Grades) -> dict[str, Any]:
    """The part of a line of the log for `grades`."""
    return {
        "no_mistake": round(grades.without_mistake, 4),
        "by_stage": {
            stage: round(share, 4) for stage, share in grades.without_mistake_by_stage.items()
        },
        "exact": round(grades.exact, 4),
    }


def _report(entry: dict[str, Any]) -> None:
    losses, grades = entry["losses"], entry["grades"]
    print(
        f"round {entry['round']}: "
        f"policy loss {losses['policy']:.3f}, result loss {losses['result']:.3f}, "
        f"no mistake {grades['alone']['no_mistake']:.1%} alone, "
        f"{grades['searching']['no_mistake']:.1%} searching, "
        f"{sum(entry['seconds'].values()):.0f} s",
        flush=True,
    )


def main() -> None:
    """Reads the command line, and runs."""
    parser = argparse.ArgumentParser(
        description="Teach a net to play by letting it play against itself."
    )
    parser.add_argument("folder", type=Path, help="where to keep everything about the run")
    add_config_option(parser)
    parser.add_argument(
        "--rounds", type=int, default=30, help="how many rounds to run in all (default: 30)"
    )
    add_device_option(parser)
    args = parser.parse_args()
    learn(args.folder, args.config, args.rounds, args.device)


if __name__ == "__main__":
    main()
