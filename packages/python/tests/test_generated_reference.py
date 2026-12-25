"""The tests that are generated with a project fail with its stubs and pass with real handlers.

The project is the snapshot for `testing_data/openapi_schemas/user_crud.yaml`. Its tests call the
generated server through the generated client.
"""

from __future__ import annotations

import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

import pytest

TESTS = Path(__file__).parents[3] / "crates/spikard-codegen/tests"
PROJECTS = TESTS / "fixtures/matrix/openapi_3_0/python"
# Each operation of the document has one test.
OPERATIONS = 9


def _results(directory: Path) -> tuple[int, int]:
    """How many tests ran and how many of them failed."""
    report = directory / "report.xml"
    report.unlink(missing_ok=True)
    result = subprocess.run(
        [sys.executable, "-m", "pytest", "-p", "no:cacheprovider", f"--junitxml={report}", "api"],
        cwd=directory,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    assert report.exists(), result.stdout + result.stderr
    suite = ET.parse(report).getroot().find("testsuite")  # noqa: S314 - pytest wrote it
    assert suite is not None
    # An error is a problem of the project itself, not an answer that a test refuses.
    assert suite.get("errors") == "0", result.stdout
    return int(suite.get("tests", 0)), int(suite.get("failures", 0))


@pytest.mark.parametrize("models", ["msgspec", "dataclass"])
def test_the_generated_tests_pass_once_the_handlers_are_written(models: str, tmp_path: Path) -> None:
    api = tmp_path / "api"
    api.mkdir()
    for file in (PROJECTS / models / "user_crud.yaml").glob("*.txt"):
        (api / file.stem).write_text(file.read_text(encoding="utf-8"), encoding="utf-8")
    assert _results(tmp_path) == (OPERATIONS, OPERATIONS)

    handlers = (TESTS / "reference/handlers.py").read_text(encoding="utf-8")
    (api / "handlers.py").write_text(handlers, encoding="utf-8")
    assert _results(tmp_path) == (OPERATIONS, 0)
