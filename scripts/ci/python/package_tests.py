"""Run the package tests of one Tier 1 or Tier 2 binding, print how many ran and fail when none did.

Several runners exit 0 when they find no test: `go test`, `mvn verify`, `gradle test`, `mix test` and
`pnpm run` with a missing script. The count comes from the runner's report or summary, never from its status.

usage: package_tests.py LANGUAGE

The package and its dependencies must be installed and the native library built, as ci-bindings.yaml does. The
status is the runner's own if that is not 0, 127 if the runner is not installed, and 1 if no test ran.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator

ROOT = Path(__file__).resolve().parents[3]
FFI_LIBRARIES = ROOT / "target/release"
TOOL_MISSING = 127
ANSI = re.compile(r"\x1b\[[0-9;]*m")


class CountError(Exception):
    """A report or summary that does not state a count."""


@dataclass(frozen=True)
class Counts:
    """How many tests a runner collected, and how many of those it skipped."""

    collected: int
    skipped: int

    @property
    def ran(self) -> int:
        """The tests that ran."""
        return self.collected - self.skipped


def one_file(directory: Path, pattern: str) -> Path:
    """Return the only file under a directory that matches."""
    found = sorted(directory.rglob(pattern))
    if len(found) != 1:
        message = f"expected one {pattern} under {directory}, found {len(found)}"
        raise CountError(message)
    return found[0]


def report_files(directory: Path, pattern: str) -> list[Path]:
    """Return the reports a runner wrote."""
    files = sorted(directory.rglob(pattern))
    if not files:
        message = f"the runner wrote no {pattern} report, so it ran no test"
        raise CountError(message)
    return files


def xml_elements(path: Path) -> Iterator[ET.Element]:
    """Every element of a report, which a runner on this machine has just written."""
    return ET.parse(path).getroot().iter()  # noqa: S314


def read_junit(directory: Path, _output: str) -> Counts:
    """Count the test cases of every JUnit XML report."""
    cases = [case for path in report_files(directory, "*.xml") for case in xml_elements(path) if case.tag == "testcase"]
    return Counts(len(cases), sum(case.find("skipped") is not None for case in cases))


def read_trx(directory: Path, _output: str) -> Counts:
    """Count the results of every `dotnet test --logger trx` report."""
    outcomes = [
        element.get("outcome")
        for path in report_files(directory, "*.trx")
        for element in xml_elements(path)
        if element.tag.endswith("}UnitTestResult")
    ]
    return Counts(len(outcomes), outcomes.count("NotExecuted"))


def read_rspec(directory: Path, _output: str) -> Counts:
    """Read the summary of the `rspec --format json` report."""
    summary = json.loads(one_file(directory, "*.json").read_text(encoding="utf-8"))["summary"]
    return Counts(summary["example_count"], summary["pending_count"])


def read_go(_directory: Path, output: str) -> Counts:
    """Count the verdicts of the top-level tests; `go test -v` indents those of subtests."""
    verdicts = re.findall(r"^--- (PASS|FAIL|SKIP): ", output, flags=re.MULTILINE)
    return Counts(len(verdicts), verdicts.count("SKIP"))


def read_exunit(_directory: Path, output: str) -> Counts:
    """Read the last summary line of `mix test`, for example `1 doctest, 9 tests, 0 failures, 2 skipped`."""
    summaries = re.findall(r"^.*\d+ tests?, \d+ failures?.*$", output, flags=re.MULTILINE)
    if not summaries:
        message = "mix test printed no summary, so it ran no test"
        raise CountError(message)
    collected = re.findall(r"(\d+) (?:doctests?|tests?|property|properties)\b", summaries[-1])
    left_out = re.findall(r"(\d+) (?:excluded|skipped|invalid)\b", summaries[-1])
    return Counts(sum(map(int, collected)), sum(map(int, left_out)))


@dataclass(frozen=True)
class Suite:
    """How to run the package tests of a binding and where its count is.

    `command` receives an empty directory for the report. `reports` is set for a runner that always writes to
    its own directory.
    """

    directory: str
    command: Callable[[Path], list[str]]
    read: Callable[[Path, str], Counts]
    reports: str | None = None


def php_extension() -> str:
    """The path of the built PHP extension."""
    suffix = "dylib" if sys.platform == "darwin" else "so"
    return str(ROOT / f"crates/spikard-php/target/release/libspikard_php.{suffix}")


SUITES: dict[str, Suite] = {
    "python": Suite(
        ".",
        lambda reports: ["uv", "run", "pytest", "packages/python/tests/", f"--junitxml={reports}/python.xml"],
        read_junit,
    ),
    "node": Suite(
        ".",
        lambda reports: [
            *("pnpm", "exec", "vitest", "run", "--root", "crates/spikard-node"),
            *("--reporter=default", "--reporter=junit", f"--outputFile.junit={reports}/node.xml"),
        ],
        read_junit,
    ),
    "ruby": Suite(
        "packages/ruby",
        lambda reports: [
            *("bundle", "exec", "rspec", "--format", "progress"),
            *("--format", "json", "--out", f"{reports}/rspec.json"),
        ],
        read_rspec,
    ),
    "php": Suite(
        "packages/php",
        lambda reports: [
            *("php", "-d", f"extension={php_extension()}", "vendor/bin/phpunit"),
            *("--log-junit", f"{reports}/php.xml", "tests"),
        ],
        read_junit,
    ),
    "elixir": Suite("packages/elixir", lambda _: ["mix", "test"], read_exunit),
    "go": Suite("packages/go", lambda _: ["go", "test", "-race", "./...", "-count=1", "-v"], read_go),
    "java": Suite(
        "packages/java", lambda _: ["mvn", "-B", "verify"], read_junit, reports="packages/java/target/surefire-reports"
    ),
    "kotlin": Suite(
        "packages/kotlin",
        lambda _: ["gradle", "test", "--no-daemon"],
        read_junit,
        reports="packages/kotlin/build/test-results/test",
    ),
    "csharp": Suite(
        "packages/csharp",
        lambda reports: [
            *("dotnet", "test", str(one_file(ROOT / "packages/csharp", "*Tests.csproj"))),
            *(
                "-p:NuGetAudit=false",
                "--configuration",
                "Release",
                "--logger",
                "trx",
                "--results-directory",
                str(reports),
            ),
        ],
        read_trx,
    ),
}


def environment() -> dict[str, str]:
    """The environment, with the release build of the C ABI on the library search paths."""
    variables = dict(os.environ)
    for name in ("LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"):
        variables[name] = os.pathsep.join(filter(None, (str(FFI_LIBRARIES), variables.get(name))))
    variables["CGO_LDFLAGS"] = f"-L{FFI_LIBRARIES} {variables.get('CGO_LDFLAGS', '')}".strip()
    return variables


def execute(command: list[str], directory: Path, variables: dict[str, str] | None = None) -> tuple[int, str]:
    """Run a command, show its output as it comes, and return its status and its output without colours.

    `variables` replaces `environment()` when the package does not come from this checkout.
    """
    variables = environment() if variables is None else variables
    program = command[0]
    if "/" not in program:
        # Windows starts `pnpm.cmd` and `mvn.cmd` only by its full name. ~keep
        program = shutil.which(program, path=variables.get("PATH")) or program
    lines = []
    # The console of a Windows runner has a code page that cannot encode every character. ~keep
    encoding = sys.stdout.encoding or "utf-8"
    with subprocess.Popen(
        [program, *command[1:]],
        cwd=directory,
        env=variables,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
    ) as process:
        for line in process.stdout or ():
            sys.stdout.write(line.encode(encoding, "replace").decode(encoding))
            sys.stdout.flush()
            lines.append(ANSI.sub("", line))
    return process.returncode, "".join(lines)


def run_suite(suite: Suite, root: Path = ROOT, variables: dict[str, str] | None = None) -> tuple[int, Counts]:
    """Run a suite and return the runner's status and the counts it reported."""
    with tempfile.TemporaryDirectory(prefix="spikard-package-tests-") as scratch:
        reports = Path(scratch)
        if suite.reports:
            reports = root / suite.reports
            # A report of an earlier run would hide that this one ran nothing. ~keep
            for stale in reports.rglob("*.xml"):
                stale.unlink()
        status, output = execute(suite.command(reports), root / suite.directory, variables)
        try:
            return status, suite.read(reports, output)
        except (CountError, ET.ParseError, json.JSONDecodeError, KeyError) as error:
            print(f"::error::{error}", file=sys.stderr)
            return status, Counts(0, 0)


def main(argv: list[str]) -> int:
    """Run the suite of the language named on the command line."""
    if len(argv) != 2 or argv[1] not in SUITES:
        print(f"usage: package_tests.py {{{','.join(SUITES)}}}", file=sys.stderr)
        return 2
    language = argv[1]
    try:
        status, counts = run_suite(SUITES[language])
    except CountError as error:
        print(f"::error::{language}: {error}", file=sys.stderr)
        return 1
    except FileNotFoundError as error:
        print(f"::error::{language}: {error.filename} is missing, so the tests cannot run", file=sys.stderr)
        return TOOL_MISSING
    print(f"{language}: {counts.collected} package tests collected, {counts.skipped} skipped, {counts.ran} ran")
    if status:
        return status
    if counts.ran <= 0:
        print(f"::error::{language}: no package test ran", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
