"""Grades an untrained net on a rented NVIDIA graphics card at Modal (modal.com).

This shows that our Rust code, the net and the graphics card work there. Modal builds a
container from the description below, starts it on a machine with a graphics card, and
stops it when the run ends. We pay only for that time. For example, from this folder:

    uv run --group modal modal run modal_app.py --config configs/small.toml

Without `--config`, the net has the default size. Only files in `configs/` are in the
container.
"""

import subprocess
from pathlib import Path

import modal

REPOSITORY = Path(__file__).parents[1]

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


@app.function(
    # Modal tries them in this order, from the cheapest to the most expensive. With only
    # one kind, a run can wait for hours until a card is free.
    gpu=["L4", "A10", "L40S", "A100-40GB"],
    # In seconds. This limits what a forgotten run can cost, though the time may start
    # again if Modal moves the run to another machine.
    timeout=10 * 60,
)
def grade(config: str) -> None:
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


@app.local_entrypoint()
def main(config: str = "") -> None:
    """Grades a net, and shows what it prints."""
    grade.remote(config)
