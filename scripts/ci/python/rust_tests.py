"""Run Rust tests with cargo-nextest and check that it ran every test that cargo knows.

usage: rust_tests.py CARGO_ARGUMENT...

The arguments select the packages and the profile. After the run, `cargo test --list` names every test of the same
selection, and the JUnit report of nextest must hold each of them, a test marked `#[ignore]` included. A filter or a
configuration that leaves tests out therefore fails. cargo-nextest runs no doctests; `cargo test --doc` does.

The status is that of nextest if it is not 0. It is 1 when a test is missing, or when there is none.
"""

from __future__ import annotations

import os
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
# nextest keeps its reports here, relative to the workspace, whatever CARGO_TARGET_DIR is. ~keep
JUNIT = ROOT / "target/nextest/default/junit.xml"
LISTED = ": test"
SHOWN = 20
INSTALL = "cargo-nextest is not installed: run `mise run rust:nextest:install`"


class CountError(Exception):
    """The tests that ran cannot be compared with those that exist."""


def nextest_is_installed() -> bool:
    """Whether cargo finds the subcommand."""
    command = ["cargo", "nextest", "--version"]
    return subprocess.run(command, cwd=ROOT, check=False, capture_output=True).returncode == 0


def reported(junit: Path) -> Counter[str]:
    """The name of each test in a JUnit report, and how many crates have a test of that name."""
    if not junit.is_file():
        raise CountError(f"cargo-nextest wrote no {junit}")
    try:
        cases = ET.parse(junit).getroot().iter("testcase")  # noqa: S314 - nextest wrote it in this run
    except ET.ParseError as error:
        raise CountError(f"{junit}: {error}") from error
    return Counter(case.get("name", "") for case in cases)


def ignored(junit: Path) -> int:
    """How many tests of a JUnit report did not run."""
    return sum(case.find("skipped") is not None for case in ET.parse(junit).getroot().iter("testcase"))  # noqa: S314


def listed(command: list[str]) -> Counter[str]:
    """The tests that `cargo test` finds. The command gets the arguments of the test harness that list them."""
    command = [*command, "--", "--list", "--format", "terse"]
    result = subprocess.run(command, cwd=ROOT, check=False, stdout=subprocess.PIPE, text=True)
    if result.returncode:
        raise CountError(f"`{' '.join(command)}` failed with status {result.returncode}")
    return Counter(line.removesuffix(LISTED) for line in result.stdout.splitlines() if line.endswith(LISTED))


def compare(ran: Counter[str], known: Counter[str]) -> str:
    """The number of tests as a sentence; raises when the two differ or are empty."""
    if not known:
        raise CountError("cargo found no test")
    if ran != known:
        missing, extra = known - ran, ran - known
        names = [f"  missing: {name}" for name in sorted(missing.elements())[:SHOWN]]
        names += [f"  unknown to cargo: {name}" for name in sorted(extra.elements())[:SHOWN]]
        counts = f"cargo knows {known.total()} tests and cargo-nextest reported {ran.total()}"
        raise CountError("\n".join([counts, *names]))
    return f"cargo-nextest reported all {known.total()} tests that cargo knows"


def check(selection: str, list_command: list[str]) -> int:
    """Compare the last run with the list of cargo, print the count and return the status."""
    try:
        ran = reported(JUNIT)
        line = f"{selection}: {compare(ran, listed(list_command))}, {ignored(JUNIT)} of them ignored"
    except CountError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(line)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a", encoding="utf-8") as file:
            file.write(f"{line}\n\n")
    return 0


def run(command: list[str]) -> int:
    """Run cargo-nextest without the report of an earlier run."""
    JUNIT.unlink(missing_ok=True)
    return subprocess.run(command, cwd=ROOT, check=False).returncode


def main(argv: list[str]) -> int:
    """Run the tests, then count them."""
    selection = argv[1:]
    if not selection:
        print("usage: rust_tests.py CARGO_ARGUMENT...", file=sys.stderr)
        return 2
    if not nextest_is_installed():
        print(f"::error::{INSTALL}", file=sys.stderr)
        return 1
    # Not `--tests`: the tests of the benchmark harness start its example programs, which only a full build makes. ~keep
    status = run(["cargo", "nextest", "run", "--locked", "--no-fail-fast", *selection])
    return status or check("Rust tests", ["cargo", "test", "--locked", "--tests", *selection])


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
