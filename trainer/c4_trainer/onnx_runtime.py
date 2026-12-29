"""Prints where the ONNX Runtime library is, for our Rust programs to load.

It is the one inside the `onnxruntime` package, so its version is locked together with the
other packages. Run `python -m c4_trainer.onnx_runtime`.
"""

from pathlib import Path

import onnxruntime


def library_path() -> Path:
    """The library's file, whose name depends on the system and the version."""
    folder = Path(onnxruntime.__file__).parent / "capi"
    # Linux: libonnxruntime.so.1.32.0, macOS: libonnxruntime.1.32.0.dylib.
    libraries = [
        *folder.glob("libonnxruntime.so.*"),
        *folder.glob("libonnxruntime.*.dylib"),
    ]
    if len(libraries) != 1:
        raise FileNotFoundError(f"expected one library for Linux or macOS in {folder}")
    return libraries[0]


if __name__ == "__main__":
    print(library_path())
