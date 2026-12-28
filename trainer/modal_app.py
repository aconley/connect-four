"""Runs `c4_trainer.learn` on a rented NVIDIA graphics card at Modal (modal.com).

Modal builds a container from the description below, starts it on a machine with a
graphics card, and stops it when the run ends. We pay only for that time. For example,
from this folder:

    uv run --group modal modal run --detach modal_app.py \
        --name squares-large --config configs/squares-large.toml --rounds 100

`--detach` keeps it going after Ctrl-C, or when this computer is switched off. To stop
it, use its page at Modal.

Everything about the run is kept in the folder `squares-large` of a Modal volume, which
is a disk that outlives the containers. To copy it to `runs/squares-large` here,
replacing an earlier copy:

    mkdir -p runs
    uv run --group modal modal volume get --force c4-runs squares-large runs

The same command goes on with a run that was interrupted. Don't start a run again while
it is still going, because both would write to the same folder. Runs with different names
can go on at the same time.
"""

import subprocess
from pathlib import Path

import modal

REPOSITORY = Path(__file__).parents[1]
RUNS = "/runs"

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
    # `--frozen` installs what the lock file names and checks the hashes, like `--locked`.
    # But `--locked` also refuses to work with Modal's own copy of PyPI.
    .run_commands("uv sync --directory /repo/trainer --frozen --no-dev")
    .add_local_file(REPOSITORY / "Cargo.toml", "/repo/Cargo.toml", copy=True)
    .add_local_file(REPOSITORY / "Cargo.lock", "/repo/Cargo.lock", copy=True)
    .add_local_file(REPOSITORY / "rust-toolchain.toml", "/repo/rust-toolchain.toml", copy=True)
    .add_local_dir(REPOSITORY / "crates", "/repo/crates", copy=True)
    .run_commands("cd /repo && cargo build --release --locked --package=c4-az")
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
    # Modal tries them in this order, from the cheapest to the most expensive. With only
    # one kind, a run can wait for hours until a card is free.
    gpu=["L4", "A10", "L40S", "A100-40GB"],
    # The tree search uses one core. The others are for Python and the graphics card's
    # driver.
    cpu=4,
    volumes={RUNS: volume},
    # In seconds. This limits what a forgotten run can cost, though the time may start
    # again if Modal moves the run to another machine.
    timeout=6 * 60 * 60,
)
def learn(name: str, config: str, rounds: int) -> None:
    """Runs `c4_trainer.learn` in the container."""
    # Prints which kind of card this is.
    subprocess.run(["nvidia-smi", "--list-gpus"], check=True)
    # Modal's own Python runs this function, and the one with our packages the training.
    subprocess.run(
        [
            *(".venv/bin/python", "-m", "c4_trainer.learn", f"{RUNS}/{name}"),
            *(f"--config={config}", f"--rounds={rounds}", "--device=cuda"),
        ],
        cwd="/repo/trainer",
        check=True,
    )


@app.local_entrypoint()
def main(name: str, config: str, rounds: int = 30) -> None:
    """Starts a run, and shows what it prints."""
    # Not `learn.remote`: Modal cancels such a call when it loses the program that waits
    # for the result, even with `--detach`.
    learn.spawn(name, config, rounds).get()
