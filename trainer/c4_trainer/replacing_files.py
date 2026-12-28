"""Writes files so that stopping at any moment leaves no half-written one."""

import os
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path


@contextmanager
def replacing(path: Path) -> Iterator[Path]:
    """Gives another name to write a file to, which becomes `path` when all is written.

    An earlier file at `path` stays until then. The name ends like that of `path`.
    """
    temporary = path.with_name(f"unfinished-{path.name}")
    yield temporary
    # This happens in one step.
    os.replace(temporary, path)
