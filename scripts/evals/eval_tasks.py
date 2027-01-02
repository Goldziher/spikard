"""The tasks of the agent evaluation: what the model is asked, and which files it has to write."""

from __future__ import annotations

import importlib.util
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from types import ModuleType

REPO_ROOT = Path(__file__).resolve().parents[2]
TASKS = Path(__file__).with_name("tasks.toml")
EXAMPLES = "examples"
START = (
    "Take the port of the server from the environment variable `PORT`, with 8000 as the default, and set it in the "
    "configuration of Spikard, which does not read the variable itself. Keep the default host."
)
LANGUAGES = ("python", "ruby", "typescript")


class EvalError(Exception):
    """The evaluation cannot give a result. The message says what to fix."""


@dataclass(frozen=True)
class Task:
    """One program to write. The tests of the example with the same topic grade it."""

    language: str
    topic: str
    files: tuple[str, ...]
    prompt: str
    expected_tests: int


def example_runner(root: Path) -> ModuleType:
    """The script of the repository that counts the passing tests of each example."""
    path = root / EXAMPLES / "run_tests.py"
    spec = importlib.util.spec_from_file_location("spikard_example_runner", path)
    if spec is None or spec.loader is None or not path.is_file():
        raise EvalError(f"{path} does not exist, so no test can grade an answer")
    module = importlib.util.module_from_spec(spec)
    # A dataclass looks its module up by name while the module runs. ~keep
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


def pass_threshold() -> float:
    """The share of attempts with the documentation that has to pass."""
    return tomllib.loads(TASKS.read_text(encoding="utf-8"))["pass_threshold"]


def load_tasks(root: Path, language: str) -> list[Task]:
    """The tasks of a language: one for each of its examples that is not excluded."""
    table = tomllib.loads(TASKS.read_text(encoding="utf-8"))
    settings = table["languages"][language]
    runner = example_runner(root)
    try:
        expected = runner.expected_counts(root / EXAMPLES, language)
    except (runner.ExamplesError, OSError) as error:
        raise EvalError(f"cannot read the examples: {error}") from error
    # `[excluded]` holds for every language, `[languages.<name>.excluded]` for an example that only one has. ~keep
    excluded = table["excluded"].keys() | settings.get("excluded", {}).keys()
    if unknown := sorted(excluded - expected.keys()):
        raise EvalError(f"{TASKS.name} excludes topics that are no {language} example: {', '.join(unknown)}")
    topics = expected.keys() - excluded
    if difference := sorted(topics ^ table["topics"].keys()):
        raise EvalError(
            f"{TASKS.name} and the {language} examples do not have the same topics: {', '.join(difference)}"
        )

    tasks = []
    for topic in sorted(topics):
        files = tuple(settings.get("files", {}).get(topic, [settings["program"]]))
        for name in files:
            if not (root / EXAMPLES / language / topic / name).is_file():
                raise EvalError(f"{EXAMPLES}/{language}/{topic}/{name} does not exist, but {TASKS.name} names it")
        parts = [table["topics"][topic], settings.get("details", {}).get(topic, "")]
        parts += [
            f"Write it in {settings['label']}. The environment: {settings['environment'].strip()}",
            START,
            f"Answer with the complete content of {' and '.join(f'`{name}`' for name in files)}, and no other file.",
        ]
        prompt = "\n\n".join(part.strip() for part in parts if part.strip())
        tasks.append(Task(language, topic, files, prompt, expected[topic]))
    return tasks


def reference_files(root: Path, task: Task) -> dict[str, str]:
    """The program of the example, which must pass the tests that grade the answers."""
    directory = root / EXAMPLES / task.language / task.topic
    return {name: (directory / name).read_text(encoding="utf-8") for name in task.files}
