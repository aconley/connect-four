"""Grades or trains a net on a rented graphics card at Modal (modal.com).

Modal builds a container from the description below, starts it on a machine with a
graphics card, and stops it when the run ends. We pay only for that time.

To grade an untrained net, which shows that our Rust code, the net and the graphics
card work there, run from this folder:

    uv run --group modal modal run modal_app.py::grade_untrained --config configs/small.toml

To train a net:

    uv run --group modal modal run --detach modal_app.py::train --name first --rounds 200

Without `--config`, the net has the default size. Only files in `configs/` are in the
container. `--detach` keeps a training run going after Ctrl-C, or when this computer is
switched off. To stop it, use its page at Modal.

Everything about a training run is kept in the folder `first`, or whatever `--name`
says, of a Modal volume, which is a disk that outlives the containers. To copy it to
`runs/first` here, replacing an earlier copy:

    mkdir -p runs
    uv run --group modal modal volume get --force c4-runs first runs

The same command goes on with a run that was interrupted, and `--rounds` counts the
rounds from the start of the run. Don't start a run again while it is still going,
because both would write to the same folder. Runs with different names can go on at the
same time.

A run stops after 6 hours, wherever it is. Starting it again loses at most one round.
"""

import re
import subprocess
from pathlib import Path

import modal

REPOSITORY = Path(__file__).parents[1]
RUNS = "/runs"
# Modal tries them in this order, from the cheapest to the most expensive. With only one
# kind, a run can wait for hours until a card is free. These are all from NVIDIA,
# so this file uses `cuda` and `nvidia-smi`. The rest of our code works without them.
GPUS = ["L4", "A10", "L40S", "A100-40GB"]

# Each step is only repeated when it, a step before it, or a file it copies has changed.
# So what changes most often comes last.
image = (
    modal.Image.debian_slim("3.13")
    .apt_install("build-essential", "curl")
    .run_commands(
        "pip install uv==0.13.15",
        # Without a toolchain: building installs the one that `rust-toolchain.toml` names.
        "curl --proto '=https' -sSf https://static.rust-lang.org/rustup/rustup-init.sh"
        " | sh -s -- -y --profile minimal --default-toolchain none",
    )
    .env({"PATH": "/root/.cargo/bin:/usr/local/bin:/usr/bin:/bin"})
    .add_local_file(
        REPOSITORY / "trainer/pyproject.toml", "/repo/trainer/pyproject.toml", copy=True
    )
    .add_local_file(REPOSITORY / "trainer/uv.lock", "/repo/trainer/uv.lock", copy=True)
    .add_local_file(
        REPOSITORY / "crates/c4-python/pyproject.toml",
        "/repo/crates/c4-python/pyproject.toml",
        copy=True,
    )
    # `--frozen` installs what the lock file names and checks the hashes, like `--locked`.
    # But `--locked` also refuses to work with Modal's own copy of PyPI.
    # First the big packages, which seldom change, without our Rust code.
    .run_commands(
        "uv sync --directory /repo/trainer --frozen --no-dev --no-install-package c4-rust"
    )
    .add_local_file(REPOSITORY / "Cargo.toml", "/repo/Cargo.toml", copy=True)
    .add_local_file(REPOSITORY / "Cargo.lock", "/repo/Cargo.lock", copy=True)
    .add_local_file(REPOSITORY / "rust-toolchain.toml", "/repo/rust-toolchain.toml", copy=True)
    .add_local_dir(REPOSITORY / "crates", "/repo/crates", copy=True)
    # Builds our Rust code. The tool for that has to be a week old, like all packages, and
    # Modal's copy of PyPI may not say how old a package is.
    .run_commands(
        "uv sync --directory /repo/trainer --frozen --no-dev"
        " --default-index https://pypi.org/simple"
    )
    .add_local_dir(REPOSITORY / "trainer/configs", "/repo/trainer/configs", copy=True)
    .add_local_dir(
        REPOSITORY / "trainer/c4_trainer",
        "/repo/trainer/c4_trainer",
        copy=True,
        ignore=["**/__pycache__"],
    )
)

app = modal.App("c4-trainer", image=image)
volume = modal.Volume.from_name("c4-runs", create_if_missing=True)


@app.function(
    gpu=GPUS,
    # In seconds. This limits what a forgotten run can cost, though the time may start
    # again if Modal moves the run to another machine.
    timeout=10 * 60,
)
def run_grade(config: str) -> None:
    """Runs `c4_trainer.grade` in the container."""
    # Prints which kind of card this is.
    subprocess.run(["nvidia-smi", "--list-gpus"], check=True)
    options = [f"--config={config}"] if config else []
    # Modal's own Python runs this function, and the one with our packages the grading.
    subprocess.run(
        [".venv/bin/python", "-m", "c4_trainer.grade", *options, "--device=cuda"],
        cwd="/repo/trainer",
        check=True,
    )


@app.function(
    gpu=GPUS,
    # The tree search uses one core. The others are for Python and the graphics card's
    # driver.
    cpu=4,
    volumes={RUNS: volume},
    # In seconds, as for `run_grade`.
    timeout=6 * 60 * 60,
)
def run_learn(name: str, config: str, rounds: int) -> None:
    """Runs `c4_trainer.learn` in the container."""
    # Prints which kind of card this is.
    subprocess.run(["nvidia-smi", "--list-gpus"], check=True)
    options = [f"--config={config}"] if config else []
    # Modal's own Python runs this function, and the one with our packages the training.
    subprocess.run(
        [
            *(".venv/bin/python", "-m", "c4_trainer.learn", f"{RUNS}/{name}"),
            *(*options, f"--rounds={rounds}", "--device=cuda"),
        ],
        cwd="/repo/trainer",
        check=True,
    )


@app.local_entrypoint()
def grade_untrained(config: str = "") -> None:
    """Grades a net with random weights, and shows what it prints."""
    run_grade.remote(config)


@app.local_entrypoint()
def train(name: str, config: str = "", rounds: int = 30) -> None:
    """Starts or goes on with a training run, and shows what it prints."""
    # The name becomes a folder in the volume.
    if not re.fullmatch(r"[A-Za-z0-9_-]+", name):
        raise SystemExit(f"--name may only have letters, digits, - and _, not {name!r}")
    # Not `run_learn.remote`: Modal cancels such a call when it loses the program that
    # waits for the result, even with `--detach`.
    run_learn.spawn(name, config, rounds).get()
