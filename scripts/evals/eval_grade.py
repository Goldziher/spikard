"""Run the tests of an example against a program in a scratch project.

The program was written by a model, so treat it as untrusted code. It gets no variable that looks like a secret, but it
runs with the rights of the user who started the evaluation.
"""

from __future__ import annotations

import contextlib
import os
import re
import shutil
import signal
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

from eval_tasks import EXAMPLES, EvalError, Task, example_runner, reference_files

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

TIMEOUT_SECONDS = 600.0
OUTPUT_LIMIT = 6000
SECRET_NAME = re.compile(r"ANTHROPIC|KEY|TOKEN|SECRET|PASSW|CREDENTIAL", re.IGNORECASE)
# `uv run` sets it for this script, and the tests of the Python examples need the environment of the repository. ~keep
DROPPED = frozenset({"VIRTUAL_ENV"})
# The commands of examples/run_tests.py for a project outside the repository, whose packages are installed inside. ~keep
COMMANDS: dict[str, tuple[str, ...]] = {
    "python": (
        *("uv", "run", "--project", "{root}", "--no-sync", "pytest", "{project}", "-c", "{root}/pyproject.toml"),
        *("--rootdir", "{project}", "--confcutdir", "{project}", "-p", "no:cacheprovider", "--junitxml={report}"),
    ),
    "typescript": (
        *("{root}/examples/typescript/node_modules/.bin/vitest", "run", "--root", "{project}"),
        *("--reporter=default", "--reporter=junit", "--outputFile.junit={report}"),
    ),
    "ruby": (
        *("bundle", "exec", "rspec", "{project}", "--pattern", "*/spec/*_spec.rb"),
        *("--format", "documentation", "--format", "json", "--out", "{report}"),
    ),
}


@dataclass(frozen=True)
class Grade:
    """The result of the tests of one program."""

    passed: bool
    tests_passed: int
    output: str


def child_environment(root: Path, language: str, environ: Mapping[str, str]) -> dict[str, str]:
    """The environment of the tests, without the API key and every other variable that looks like a secret."""
    kept = {name: value for name, value in environ.items() if name not in DROPPED and not SECRET_NAME.search(name)}
    if language == "ruby":
        kept["BUNDLE_GEMFILE"] = str(root / EXAMPLES / "ruby/Gemfile")
    return kept


def write_project(root: Path, task: Task, files: Mapping[str, str], project: Path) -> None:
    """Copy the support files and the tests of the example, and put the program in the place of the original one."""
    source = root / EXAMPLES / task.language
    project.mkdir()
    for path in sorted(source.iterdir()):
        if path.is_file():
            shutil.copy2(path, project / path.name)
    shutil.copytree(
        source / task.topic, project / task.topic, ignore=shutil.ignore_patterns("__pycache__", "node_modules")
    )
    for name in task.files:
        (project / task.topic / name).write_text(files[name], encoding="utf-8")
    if (packages := source / "node_modules").is_dir():
        (project / "node_modules").symlink_to(packages, target_is_directory=True)


def run(command: Sequence[str], cwd: Path, env: Mapping[str, str], timeout: float) -> tuple[int | None, str]:
    """Run the tests. The status is None when they were stopped, together with every server they started."""
    try:
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
            start_new_session=True,
        )
    except OSError as error:
        raise EvalError(f"cannot start {command[0]}: {error}") from error
    status: int | None = None
    try:
        output, _ = process.communicate(timeout=timeout)
        status = process.returncode
    except subprocess.TimeoutExpired:
        output = f"stopped after {timeout:g} seconds"
    finally:
        with contextlib.suppress(ProcessLookupError):
            os.killpg(process.pid, signal.SIGKILL)
        process.wait()
    return status, output


def grade(root: Path, task: Task, files: Mapping[str, str], timeout: float = TIMEOUT_SECONDS) -> Grade:
    """Test a program. It passes when every test of the example ran and passed."""
    runner = example_runner(root)
    with tempfile.TemporaryDirectory(prefix="spikard-eval-", ignore_cleanup_errors=True) as directory:
        project, report = Path(directory).resolve() / "project", Path(directory).resolve() / "report"
        write_project(root, task, files, project)
        values = {"root": root, "project": project, "report": report}
        command = [part.format(**values) for part in COMMANDS[task.language]]
        status, output = run(command, project, child_environment(root, task.language, os.environ), timeout)
        try:
            passed = runner.LANGUAGES[task.language].count(output, report)[task.topic]
        except (runner.ExamplesError, SyntaxError, ValueError, KeyError):
            # The tests did not get as far as a report. ~keep
            passed = 0
    return Grade(status == 0 and passed == task.expected_tests, passed, output[-OUTPUT_LIMIT:])


def check_references(root: Path, tasks: Sequence[Task]) -> None:
    """Require that the program of each example passes in a scratch project. Otherwise every answer would fail too."""
    for task in tasks:
        result = grade(root, task, reference_files(root, task))
        if not result.passed:
            raise EvalError(
                f"the {task.language} example {task.topic} fails its own tests in a scratch project "
                f"({result.tests_passed} of {task.expected_tests} passed), so no answer can be graded. Build the package "
                f"with `mise run examples:{task.language}` first.\n{result.output}"
            )
