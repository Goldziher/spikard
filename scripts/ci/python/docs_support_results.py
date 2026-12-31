"""Read the reports of the generated e2e suites and record which fixture categories failed.

`suite_counts.py run LANGUAGE` in crates/spikard-e2e-http keeps the reports of each run when E2E_REPORTS names a
directory:

    <language>/run.json      {"status": exit status of the runner, "problems": what the count check reported}
    <language>/output.log    the output, for a runner that writes no report
    <language>/reports/      the report files of the runner

`check_ffi.py smoke` leaves run.json and output.log of the C smoke test under `ffi`. That test names no category, so it
passes or it does not.

The count check proves that a suite ran every fixture. So a category passed when its suite is complete and no failed
test belongs to the category.
"""

from __future__ import annotations

import json
import re
import xml.etree.ElementTree as ET
from collections import Counter
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable
    from pathlib import Path

AFFIX_RE = re.compile(r"^test|(?:tests?|spec)$")
SMOKE_RE = re.compile(r"^[1-9]\d* checks, 0 failures$", re.MULTILINE)


class ReportError(Exception):
    """A report is missing or cannot be read."""


def normal(text: str) -> str:
    """The form in which names of all languages compare equal."""
    return re.sub(r"[^a-z0-9]", "", text.lower())


def files(directory: Path, pattern: str) -> list[Path]:
    """The report files of a suite."""
    found = sorted(directory.joinpath("reports").rglob(pattern))
    if not found:
        raise ReportError(f"{directory.name}: the reports hold no {pattern} file")
    return found


def c_smoke(directory: Path) -> list[tuple[str, ...]]:
    """No failed tests of the C smoke test, if its output shows that checks ran and none failed."""
    try:
        output = (directory / "output.log").read_text(encoding="utf-8")
    except FileNotFoundError as error:
        raise ReportError(f"{directory.name}: output.log is missing") from error
    if not SMOKE_RE.search(output):
        raise ReportError(f"{directory.name}: the output shows no run of checks without a failure")
    return []


def junit(directory: Path) -> list[tuple[str, ...]]:
    """The failed cases of a JUnit report: the class or file, then the name."""
    return [
        (case.get("classname") or case.get("class") or "", case.get("file") or "", case.get("name") or "")
        for path in files(directory, "*.xml")
        for case in ET.parse(path).getroot().iter("testcase")  # noqa: S314
        if case.find("failure") is not None or case.find("error") is not None
    ]


def trx(directory: Path) -> list[tuple[str, ...]]:
    """The failed results in the report of `dotnet test --logger trx`."""
    return [
        (element.get("testName") or "",)
        for path in files(directory, "*.trx")
        for element in ET.parse(path).getroot().iter()  # noqa: S314
        if element.tag.endswith("}UnitTestResult") and element.get("outcome") == "Failed"
    ]


def rspec(directory: Path) -> list[tuple[str, ...]]:
    """The failed examples in the report of `rspec --format json`."""
    return [
        (example["file_path"],)
        for path in files(directory, "*.json")
        for example in json.loads(path.read_text(encoding="utf-8"))["examples"]
        if example["status"] == "failed"
    ]


def dart(directory: Path) -> list[tuple[str, ...]]:
    """The failed tests in the report of `dart test --file-reporter json:`."""
    failed = []
    for path in files(directory, "*.json"):
        suites: dict[int, str] = {}
        tests: dict[int, str] = {}
        for line in path.read_text(encoding="utf-8").splitlines():
            event = json.loads(line) if line.startswith("{") else {}
            if event.get("type") == "suite":
                suites[event["suite"]["id"]] = event["suite"]["path"]
            elif event.get("type") == "testStart":
                tests[event["test"]["id"]] = suites[event["test"]["suiteID"]]
            elif event.get("type") == "testDone" and event["result"] != "success":
                failed.append((tests[event["testID"]],))
    return failed


def printed(pattern: str) -> Callable[[Path], list[tuple[str, ...]]]:
    """Read the failed tests from the output of a runner that writes no report."""

    def read(directory: Path) -> list[tuple[str, ...]]:
        try:
            output = (directory / "output.log").read_text(encoding="utf-8")
        except FileNotFoundError as error:
            raise ReportError(f"{directory.name}: output.log is missing") from error
        return [(match[1],) for match in re.finditer(pattern, output, re.MULTILINE)]

    return read


READERS: dict[str, Callable[[Path], list[tuple[str, ...]]]] = {
    "ffi": c_smoke,
    "python": junit,
    "node": junit,
    "wasm": junit,
    "php": junit,
    "java": junit,
    "kotlin": junit,
    "kotlin_android": junit,
    "csharp": trx,
    "ruby": rspec,
    "dart": dart,
    "go": printed(r"^--- FAIL: (\w+)"),
    "elixir": printed(r"^\s+\d+\) test .* \((\S+)\)$"),
    "swift": printed(r"^Test Case '(.+)' failed"),
    "zig": printed(r"^error: '(.+)' failed"),
}


def category_of(labels: Iterable[str], categories: dict[str, str]) -> str | None:
    """The category that a class, file or test name belongs to; `categories` maps normalised names to categories."""
    for label in labels:
        for part in re.findall(r"\w+", label):
            if found := categories.get(normal(part)) or categories.get(AFFIX_RE.sub("", normal(part))):
                return found
    return None


def read_suite(directory: Path, categories: dict[str, str]) -> dict[str, object]:
    """The failures of one suite by category, and whether it ran every fixture."""
    run = json.loads((directory / "run.json").read_text(encoding="utf-8"))
    problems = list(run["problems"])
    try:
        failed = READERS[directory.name](directory)
    except (ReportError, ET.ParseError, KeyError, json.JSONDecodeError) as error:
        failed = []
        problems.append(f"the report cannot be read: {error}")
    if bool(run["status"]) != bool(failed):
        problems.append(f"the runner exited with {run['status']}, but its report has {len(failed)} failed tests")
    found = Counter(category_of(labels, categories) for labels in failed)
    if unknown := found.pop(None, 0):
        problems.append(f"{unknown} failed tests belong to no known category")
    return {"complete": not problems, "problems": problems, "failed": dict(sorted(found.items()))}


def collect(reports: Path, categories: dict[str, str]) -> dict[str, dict[str, object]]:
    """Read every suite that left a run.json, by language."""
    suites = {
        path.parent.name: read_suite(path.parent, categories)
        for path in sorted(reports.glob("*/run.json"))
        if path.parent.name in READERS
    }
    if not suites:
        raise ReportError(f"{reports} holds no e2e run")
    return suites
