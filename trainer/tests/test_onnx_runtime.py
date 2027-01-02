from pathlib import Path

import onnxruntime
import pytest

from c4_trainer.onnx_runtime import library_path


def test_the_library_is_the_one_of_the_onnxruntime_package() -> None:
    library = library_path()
    assert library.is_file()
    assert library.is_relative_to(Path(onnxruntime.__file__).parent)
    assert onnxruntime.__version__ in library.name


@pytest.mark.parametrize(
    "names",
    [[], ["libonnxruntime.so.1", "libonnxruntime.so.2"]],
    ids=["none", "several"],
)
def test_there_has_to_be_exactly_one_library(
    names: list[str], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # As if the package were in `tmp_path`.
    monkeypatch.setattr(onnxruntime, "__file__", str(tmp_path / "__init__.py"))
    (tmp_path / "capi").mkdir()
    for name in names:
        (tmp_path / "capi" / name).touch()
    with pytest.raises(FileNotFoundError, match="expected one library"):
        library_path()
