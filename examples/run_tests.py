#!/usr/bin/env python3
"""Run the example tests of one language and check that every example was tested.

A test command that collects nothing can exit 0, so the exit code alone does not show that the examples
ran. This script counts the tests that passed in each example and compares them with test-counts.toml.

    run_tests.py LANGUAGE

It fails when the test command fails, when an example has another number of passing tests than the table
says, when an example and the table do not match, when an example has no README.md, and when an example
uses something other than the public API.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tempfile
import tomllib
import xml.etree.ElementTree as ET
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable, Sequence

EXAMPLES = Path(__file__).resolve().parent
REPORT = "@REPORT@"
ANSI_ESCAPE = re.compile(r"\x1b\[[0-9;]*m")
CARGO_PASS = re.compile(r"^test (?P<module>\w+)::\S+(?: - should panic)? \.\.\. ok$", re.MULTILINE)


class ExamplesError(Exception):
    """Examples or a table that cannot be checked."""


@dataclass(frozen=True)
class Language:
    """How to find, run and count the examples of a language."""

    command: Sequence[str]
    entry_point: str
    sources: str
    private: re.Pattern[str]
    count: Callable[[str, Path], Counter[str]]


def count_cargo(output: str, _report: Path) -> Counter[str]:
    """Count the passing tests per top-level module, which is named after the example."""
    passed = CARGO_PASS.findall(ANSI_ESCAPE.sub("", output))
    return Counter(module.replace("_", "-") for module in passed)


def count_junit(_output: str, report: Path) -> Counter[str]:
    """Count the passing tests per example directory in a pytest JUnit report."""
    if not report.is_file():
        raise ExamplesError("pytest wrote no report")
    # The report was written by the pytest process started above. ~keep
    cases = ET.parse(report).getroot().iter("testcase")  # noqa: S314
    passed = [case for case in cases if not any(case.find(tag) is not None for tag in ("failure", "error", "skipped"))]
    modules = [case.get("classname", "").split(".") for case in passed]
    return Counter(parts[parts.index("tests") - 1] for parts in modules if "tests" in parts[1:])


LANGUAGES = {
    "rust": Language(
        command=("cargo", "test", "--locked", "--package", "spikard-examples"),
        entry_point="main.rs",
        sources="*.rs",
        private=re.compile(r"test_apps|\bspikard_\w+"),
        count=count_cargo,
    ),
    "python": Language(
        command=("uv", "run", "pytest", "examples/python", f"--junitxml={REPORT}"),
        entry_point="app.py",
        sources="*.py",
        private=re.compile(r"test_apps|\b_spikard\b|\bspikard\._"),
        count=count_junit,
    ),
}


def expected_counts(examples: Path, language: str) -> dict[str, int]:
    """Read the expected number of tests of each example of a language."""
    table = tomllib.loads((examples / "test-counts.toml").read_text(encoding="utf-8")).get(language)
    if not table:
        raise ExamplesError(f"test-counts.toml lists no {language} example")
    for name, count in table.items():
        if type(count) is not int or count < 1:
            raise ExamplesError(f"test-counts.toml: {language}.{name} must be a positive integer, not {count!r}")
    return table


def layout_problems(examples: Path, name: str, expected: dict[str, int]) -> list[str]:
    """Compare the example directories with the table and check the files of each."""
    language = LANGUAGES[name]
    root = examples / name
    found = {path.parent.name for path in root.glob(f"*/{language.entry_point}")}
    problems = [f"{name}/{topic} is not in test-counts.toml" for topic in sorted(found - expected.keys())]
    problems += [f"{name}/{topic} has no {language.entry_point}" for topic in sorted(expected.keys() - found)]
    problems += [
        f"{name}/{topic} has no README.md" for topic in sorted(found) if not (root / topic / "README.md").is_file()
    ]
    for path in sorted(root.rglob(language.sources)):
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
            match = language.private.search(line)
            if match:
                problems.append(f"{path.relative_to(examples)}:{number} uses {match[0]}, which is not public")
    return problems


def count_problems(expected: dict[str, int], passed: Counter[str]) -> list[str]:
    """Compare the number of passing tests of each example with the table."""
    return [
        f"{topic}: {passed[topic]} tests passed, expected {expected.get(topic, 0)}"
        for topic in sorted(expected.keys() | passed.keys())
        if passed[topic] != expected.get(topic, 0)
    ]


def run_command(command: Sequence[str], cwd: Path) -> tuple[int, str]:
    """Run a command, print its output as it arrives and return its status and output."""
    lines = []
    with subprocess.Popen(
        command,
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
    ) as process:
        for line in process.stdout or ():
            sys.stdout.write(line)
            sys.stdout.flush()
            lines.append(line)
    return process.returncode, "".join(lines)


def check(name: str, examples: Path = EXAMPLES, command: Sequence[str] | None = None) -> int:
    """Run and count the examples of one language. Return the exit status."""
    language = LANGUAGES[name]
    expected = expected_counts(examples, name)
    problems = layout_problems(examples, name, expected)
    with tempfile.TemporaryDirectory() as directory:
        report = Path(directory) / "report.xml"
        filled = [part.replace(REPORT, str(report)) for part in command or language.command]
        status, output = run_command(filled, examples.parent)
        passed = language.count(output, report) if status == 0 else Counter()
    if status:
        problems.append(f"the test command exited with {status}")
    else:
        problems += count_problems(expected, passed)

    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    print(
        f"{name} examples: {passed.total()} tests passed in {len(passed)} examples, expected {sum(expected.values())}"
    )
    return 1 if problems else 0


def main(argv: Sequence[str] | None = None) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description="Run the example tests of one language and check their number.")
    parser.add_argument("language", choices=sorted(LANGUAGES))
    try:
        return check(parser.parse_args(argv).language)
    except (ExamplesError, tomllib.TOMLDecodeError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
