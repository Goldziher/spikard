#!/usr/bin/env python3
"""Run an e2e suite and compare what it collected and skipped with fixtures/skips.toml.

A suite that collects nothing exits 0, so an exit code alone does not show that the tests ran. The
expected numbers of a suite are the fixture tree, minus the fixtures that skips.toml lists for it,
plus the tests of the suite that no fixture produces.

A suite that runs against the mock server is called `contract-<language>` everywhere, because it does not
test the binding (ADR 0034).

    suite_counts.py run LANGUAGE [--reports DIR] -- COMMAND...
        Run COMMAND, then check its report. `@REPORTS@` in COMMAND becomes an empty directory for the
        report. With --reports the runner always writes to DIR; old reports there are deleted first.
        The exit status is COMMAND's own if that is not 0, and otherwise 1 if a check failed.
        If E2E_REPORTS names a directory, its LANGUAGE directory keeps the report, the output and the result
        for scripts/ci/python/docs_support_matrix.py.
    suite_counts.py verify
        Check skips.toml against the fixture tree without running a suite.
    suite_counts.py table
        Print the expected counts and the skip list as Markdown, for the support matrix.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import xml.etree.ElementTree as ET
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable

REPO_ROOT = Path(__file__).resolve().parents[3]
GAPS = "crates/spikard-e2e-http/binding-gaps.json"
TOOLCHAIN_MISSING = 127
# `contract_suites` lists every suite without a harness. These two do not use the mock server: `rust` calls the
# crates in the test process, and `brew` checks the command-line tool. ~keep
NO_SERVER = frozenset({"brew", "rust"})
EFFECTS = {
    "omitted": "no test",
    "skipped": "skipped at run time",
    "empty": "passes without checking anything",
}


class CountError(Exception):
    """A skip list or a report that cannot be used."""


def contract_suites(root: Path) -> frozenset[str]:
    """Return the languages whose suite runs against the mock server and not against the binding."""
    gaps = json.loads((root / GAPS).read_text(encoding="utf-8"))
    return frozenset(gaps["contract_suites"]) - NO_SERVER


def suite_name(language: str, contracts: frozenset[str]) -> str:
    """Return the name that logs, CI and tables use for a suite."""
    return f"contract-{language.replace('_', '-')}" if language in contracts else language


@dataclass(frozen=True)
class Counts:
    """Number of tests a suite collects, and how many of those it skips."""

    collected: int
    skipped: int


@dataclass(frozen=True)
class Fixture:
    """The part of a fixture that decides whether a suite has a test for it."""

    id: str
    category: str
    description: str
    skip_languages: tuple[str, ...] | None


def load_fixtures(directory: Path) -> list[Fixture]:
    """Load every fixture that alef generates tests from."""
    fixtures = []
    for path in sorted(directory.rglob("*.json")):
        if path.name == "schema.json" or path.name.startswith("_"):
            continue
        content = json.loads(path.read_text(encoding="utf-8"))
        for entry in content if isinstance(content, list) else [content]:
            if entry.get("kind") == "docs_only":
                continue
            skip = entry.get("skip")
            fixtures.append(
                Fixture(
                    id=entry["id"],
                    category=entry.get("category") or path.stem,
                    description=entry.get("description", ""),
                    skip_languages=None if skip is None else tuple(skip.get("languages", ())),
                )
            )
    return fixtures


@dataclass
class SkipList:
    """fixtures/skips.toml, resolved against a fixture tree."""

    languages: list[str]
    recorded: dict[str, int]
    entries: list[dict[str, Any]]
    extras: list[dict[str, Any]]
    fixtures: list[Fixture]
    how: dict[tuple[str, str], str] = field(default_factory=dict)
    problems: list[str] = field(default_factory=list)

    @classmethod
    def load(cls, directory: Path) -> SkipList:
        """Read the skip list and the fixtures next to it, and collect every contradiction."""
        data = tomllib.loads((directory / "skips.toml").read_text(encoding="utf-8"))
        skips = cls(
            languages=data["languages"],
            recorded=data["fixtures"],
            entries=data.get("skip", []),
            extras=data.get("extra", []),
            fixtures=load_fixtures(directory),
        )
        skips._resolve()
        skips._check_tree()
        return skips

    def _resolve(self) -> None:
        ids = {fixture.id for fixture in self.fixtures}
        for entry in [*self.entries, *self.extras]:
            if not entry.get("reason", "").strip():
                self.problems.append(f"skips.toml has an entry without a reason: {entry}")
        for extra in self.extras:
            self._check_language(extra["language"])
        for entry in self.entries:
            if entry["how"] not in EFFECTS:
                self.problems.append(f"skips.toml: `how` must be one of {sorted(EFFECTS)}, not `{entry['how']}`")
            selected = list(entry.get("fixtures", []))
            if "category" in entry:
                members = [fixture.id for fixture in self.fixtures if fixture.category == entry["category"]]
                if not members:
                    self.problems.append(f"skips.toml lists category `{entry['category']}`, which has no fixtures")
                selected += members
            for language in entry["languages"]:
                self._check_language(language)
                for fixture_id in selected:
                    if (language, fixture_id) in self.how:
                        self.problems.append(f"skips.toml lists `{fixture_id}` twice for {language}")
                    self.how[language, fixture_id] = entry["how"]
            self.problems += [
                f"skips.toml lists fixture `{fixture_id}`, which does not exist"
                for fixture_id in selected
                if fixture_id not in ids
            ]

    def _check_language(self, language: str) -> None:
        if language not in self.languages:
            self.problems.append(f"skips.toml names `{language}`, which is not in its `languages`")

    def _check_tree(self) -> None:
        present = Counter(fixture.category for fixture in self.fixtures)
        self.problems += [
            f"category `{category}` has {present[category]} fixture(s), but skips.toml records "
            f"{self.recorded.get(category, 0)}"
            for category in sorted(present.keys() | self.recorded.keys())
            if present[category] != self.recorded.get(category, 0)
        ]
        for fixture in self.fixtures:
            if fixture.skip_languages is None:
                continue
            # alef reads an empty language list as every language. A language whose whole category is
            # skipped may still get a test that skips itself. ~keep
            self.problems += [
                f"fixture `{fixture.id}` skips {language}, but skips.toml does not list it as omitted or skipped"
                for language in fixture.skip_languages or self.languages
                if self.how.get((language, fixture.id)) not in ("omitted", "skipped")
            ]

    def _matching(self, language: str, how: str) -> list[Fixture]:
        return [fixture for fixture in self.fixtures if self.how.get((language, fixture.id)) == how]

    def expected(self, language: str) -> Counts:
        """Return the counts that the runner of a language must report."""
        if language not in self.languages:
            message = f"no e2e suite is recorded for `{language}` in skips.toml"
            raise CountError(message)
        extras = [extra for extra in self.extras if extra["language"] == language]
        return Counts(
            collected=len(self.fixtures)
            - len(self._matching(language, "omitted"))
            + sum(len(extra["tests"]) for extra in extras),
            skipped=len(self._matching(language, "skipped"))
            + sum(len(extra["tests"]) for extra in extras if extra.get("skipped", False)),
        )

    def inline_names(self, language: str) -> set[str]:
        """Normalised names of the generated tests that may skip themselves or check nothing."""
        names = {
            _normalise(name)
            for how in ("skipped", "empty")
            for fixture in self._matching(language, how)
            for name in (fixture.id.lstrip("0123456789_"), fixture.description)
        }
        for extra in self.extras:
            if extra["language"] == language and extra.get("skipped", False):
                names.update(_normalise(name) for name in extra["tests"])
        return names - {""}


def _normalise(text: str) -> str:
    return re.sub(r"[^a-z0-9]", "", text.lower())


# Where each suite keeps its generated tests, and how one of them marks itself as skipped. ~keep
MARKERS: dict[str, tuple[str, str]] = {
    "rust": ("rust/tests/*.rs", r"#\[ignore|// Unsupported: "),
    "python": ("python/tests/*.py", r"@pytest\.mark\.(skip|xfail)"),
    "node": ("node/tests/*.ts", r"\.(skip|skipIf|todo|fails)\("),
    "wasm": ("wasm/tests/*.ts", r"\.(skip|skipIf|todo|fails)\("),
    "ruby": ("ruby/spec/**/*_spec.rb", r"^\s*(skip|pending|xit)\b"),
    "php": ("php/tests/**/*.php", r"markTest(Skipped|Incomplete)\("),
    "elixir": ("elixir/test/**/*.exs", r"@(tag|moduletag|describetag) :?skip"),
    "go": ("go/*_test.go", r"\bt\.Skip"),
    "java": ("java/src/test/**/*.java", r"@Disabled|Assumptions\.assume"),
    "csharp": ("csharp/tests/**/*.cs", r"\bSkip\s*="),
    "kotlin": ("kotlin/src/test/**/*.kt", r"@Disabled|Assumptions\.assume"),
    "kotlin_android": ("kotlin_android/src/test/**/*.kt", r"@Disabled|Assumptions\.assume"),
    "dart": ("dart/test/**/*.dart", r"markTestSkipped\(|\bskip:"),
    "swift": ("swift_e2e/Tests/**/*.swift", r"XCTSkip"),
    "zig": ("zig/src/*_test.zig", r"error\.SkipZigTest"),
}
# A marker sits in the body of its test, or in an attribute above it. ~keep
LINES_BEFORE = 6
LINES_AFTER = 3


def unlisted_markers(language: str, e2e: Path, allowed: set[str]) -> list[str]:
    """Find skip markers in generated tests that skips.toml does not account for."""
    if language not in MARKERS:
        message = f"suite_counts.py does not know the skip markers of `{language}`"
        raise CountError(message)
    pattern, marker = MARKERS[language]
    files = sorted(e2e.glob(pattern))
    if not files:
        return [f"no generated tests match e2e/{pattern}"]
    problems = []
    for path in files:
        lines = path.read_text(encoding="utf-8").splitlines()
        for number, line in enumerate(lines):
            if not re.search(marker, line):
                continue
            nearby = _normalise(" ".join(lines[max(0, number - LINES_BEFORE) : number + LINES_AFTER + 1]))
            if not any(name in nearby for name in allowed):
                problems.append(f"{path.relative_to(e2e.parent)}:{number + 1} has a skip that skips.toml does not list")
    return problems


# A test that finds no SUT_URL must fail. With a default address it can pass against whatever listens there. ~keep
URL_FALLBACK = re.compile(
    r"SUT_URL\W.{0,60}?(?:https?://(?:localhost|127\.0\.0\.1):\d+|\|\| mock_server_url\(\))", re.DOTALL
)
# The check does not apply to these suites yet: alef renders their tests, and the file named here, below `src/e2e`
# in alef 1.0.3, writes the default. Remove a language as soon as its tests are rendered without one, by alef or by
# spikard-e2e-http, and add none. ~keep
KNOWN_URL_FALLBACKS = {
    "python": "templates/python/http_test.jinja",
    "node": "templates/typescript/http_test.jinja",
    "elixir": "codegen/elixir/http.rs",
    "go": "codegen/go/test_function.rs",
    "java": "templates/java/http_test_open.jinja",
    "swift": "codegen/swift/http.rs",
}


def url_fallbacks(language: str, e2e: Path) -> list[str]:
    """Find generated tests that use a default address when SUT_URL is not set."""
    pattern, _ = MARKERS[language]
    return [
        f"{path.relative_to(e2e.parent)} falls back to a default address when SUT_URL is not set"
        for path in sorted(e2e.glob(pattern))
        if URL_FALLBACK.search(path.read_text(encoding="utf-8"))
    ]


def _reports(directory: Path, pattern: str) -> list[Path]:
    files = sorted(directory.rglob(pattern))
    if not files:
        message = f"the runner wrote no {pattern} report"
        raise CountError(message)
    return files


def read_junit(directory: Path) -> list[Counts]:
    """Count test cases per directory: the Android plugin runs the suite once per build variant."""
    runs: dict[Path, Counts] = {}
    for path in _reports(directory, "*.xml"):
        cases = list(ET.parse(path).getroot().iter("testcase"))  # noqa: S314
        previous = runs.get(path.parent, Counts(0, 0))
        runs[path.parent] = Counts(
            previous.collected + len(cases),
            previous.skipped + sum(case.find("skipped") is not None for case in cases),
        )
    return list(runs.values())


def read_trx(directory: Path) -> list[Counts]:
    """Count results in the report of `dotnet test --logger trx`."""
    outcomes = [
        element.get("outcome")
        for path in _reports(directory, "*.trx")
        for element in ET.parse(path).getroot().iter()  # noqa: S314
        if element.tag.endswith("}UnitTestResult")
    ]
    return [Counts(len(outcomes), outcomes.count("NotExecuted"))]


def read_rspec(directory: Path) -> list[Counts]:
    """Count examples in the report of `rspec --format json`."""
    summaries = [json.loads(path.read_text(encoding="utf-8"))["summary"] for path in _reports(directory, "*.json")]
    return [Counts(summary["example_count"], summary["pending_count"]) for summary in summaries]


def read_dart(directory: Path) -> list[Counts]:
    """Count finished tests in the report of `dart test --file-reporter json:`."""
    events = [
        json.loads(line)
        for path in _reports(directory, "*.json")
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.startswith("{")
    ]
    done = [event for event in events if event["type"] == "testDone" and not event["hidden"]]
    return [Counts(len(done), sum(event["skipped"] for event in done))]


def _matches(pattern: str, output: str) -> list[tuple[int, ...]]:
    found = [
        tuple(int(value or 0) for value in match.groups()) for match in re.finditer(pattern, output, flags=re.MULTILINE)
    ]
    if not found:
        message = "the runner's output has no test summary"
        raise CountError(message)
    return found


def read_cargo(output: str) -> list[Counts]:
    """Add up the summary of every test binary."""
    pattern = r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored"
    totals = [sum(column) for column in zip(*_matches(pattern, output), strict=True)]
    return [Counts(sum(totals), totals[2])]


def read_go(output: str) -> list[Counts]:
    """Count the verdicts that `go test -v` prints for top-level tests."""
    verdicts = [
        match.group(1) for match in re.finditer(r"^--- (PASS|FAIL|SKIP): Test\w+ \(", output, flags=re.MULTILINE)
    ]
    if not verdicts:
        message = "the runner's output has no test verdicts"
        raise CountError(message)
    return [Counts(len(verdicts), verdicts.count("SKIP"))]


def read_exunit(output: str) -> list[Counts]:
    """Read the summary of `mix test`."""
    return [Counts(*_matches(r"^(\d+) tests?, \d+ failures?(?:, \d+ invalid)?(?:, (\d+) skipped)?", output)[-1])]


def read_xctest(output: str) -> list[Counts]:
    """Read the summary of `swift test`, whose outermost suite is the largest."""
    return [Counts(*max(_matches(r"Executed (\d+) tests?, with (?:(\d+) tests? skipped and )?", output)))]


def read_zig(output: str) -> list[Counts]:
    """Read the summary of `zig build test --summary all`."""
    return [Counts(*_matches(r"\d+/(\d+) tests passed(?:[ (;]+(\d+) skipped)?", output)[-1])]


REPORT_READERS: dict[str, Callable[[Path], list[Counts]]] = {
    "python": read_junit,
    "node": read_junit,
    "wasm": read_junit,
    "php": read_junit,
    "java": read_junit,
    "kotlin": read_junit,
    "kotlin_android": read_junit,
    "csharp": read_trx,
    "ruby": read_rspec,
    "dart": read_dart,
}
OUTPUT_READERS: dict[str, Callable[[str], list[Counts]]] = {
    "rust": read_cargo,
    "go": read_go,
    "elixir": read_exunit,
    "swift": read_xctest,
    "zig": read_zig,
}


def mismatches(expected: Counts, runs: Iterable[Counts]) -> list[str]:
    """Describe every difference between the expected counts and each run of the suite."""
    return [
        f"the suite {what} {actual} test(s), expected {wanted}"
        for run in runs
        for what, actual, wanted in (
            ("collected", run.collected, expected.collected),
            ("skipped", run.skipped, expected.skipped),
        )
        if actual != wanted
    ]


def execute(command: list[str], *, capture: bool) -> tuple[int, str]:
    """Run the suite, showing its output as it comes, and return its status and captured output."""
    try:
        if not capture:
            return subprocess.run(command, check=False).returncode, ""
        lines = []
        with subprocess.Popen(
            command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf-8", errors="replace"
        ) as process:
            for line in process.stdout or ():
                sys.stdout.write(line)
                sys.stdout.flush()
                lines.append(re.sub(r"\x1b\[[0-9;]*m", "", line))
        return process.returncode, "".join(lines)
    except FileNotFoundError:
        message = f"`{command[0]}` is not installed, so the suite cannot run"
        raise CountError(message) from None


def run_suite(language: str, command: list[str], reports: Path | None, root: Path = REPO_ROOT) -> int:
    """Run a suite and return its exit status, or 1 if it passed but a check failed."""
    skips = SkipList.load(root / "fixtures")
    contracts = contract_suites(root)
    name = suite_name(language, contracts)
    expected = skips.expected(language)
    problems = [*skips.problems, *unlisted_markers(language, root / "e2e", skips.inline_names(language))]
    if language not in contracts | NO_SERVER | KNOWN_URL_FALLBACKS.keys():
        problems += url_fallbacks(language, root / "e2e")

    with tempfile.TemporaryDirectory(prefix=f"spikard-e2e-{language}-") as scratch:
        directory = reports or Path(scratch)
        if reports:
            for stale in reports.rglob("*.xml"):
                stale.unlink()
        command = [argument.replace("@REPORTS@", scratch) for argument in command]
        status, output = execute(command, capture=language in OUTPUT_READERS)
        try:
            if language in OUTPUT_READERS:
                runs = OUTPUT_READERS[language](output)
            else:
                runs = REPORT_READERS[language](directory)
            problems += mismatches(expected, runs)
        except (CountError, ET.ParseError, json.JSONDecodeError) as error:
            problems.append(str(error))
        if kept := os.environ.get("E2E_REPORTS"):
            keep_run(Path(kept) / language, directory, status, output, problems)

    print_problems(name, problems)
    if not problems:
        sys.stdout.write(f"{name}: {expected.collected} tests collected, {expected.skipped} skipped, as expected\n")
    return status or bool(problems)


def keep_run(target: Path, reports: Path, status: int, output: str, problems: list[str]) -> None:
    """Keep what the support matrix reads: the report files, the captured output, and the result."""
    shutil.rmtree(target, ignore_errors=True)
    # A runner that stopped early may not have created its report directory. ~keep
    if reports.is_dir():
        shutil.copytree(reports, target / "reports")
    target.mkdir(parents=True, exist_ok=True)
    (target / "output.log").write_text(output, encoding="utf-8")
    result = {"status": status, "problems": problems}
    (target / "run.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")


def print_problems(label: str, problems: Iterable[str]) -> None:
    """Report failed checks on stderr."""
    for problem in problems:
        sys.stderr.write(f"error: {label}: {problem}\n")


def render_table(skips: SkipList, contracts: frozenset[str]) -> str:
    """Render the expected counts and the skip list as Markdown."""
    lines = [
        "| Suite | Tests | Skipped at run time | Empty | Fixtures without a test |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    for language in skips.languages:
        counts = skips.expected(language)
        by_effect = Counter(how for (suite, _), how in skips.how.items() if suite == language)
        name = suite_name(language, contracts)
        lines.append(
            f"| {name} | {counts.collected} | {counts.skipped} | {by_effect['empty']} | {by_effect['omitted']} |"
        )
    lines += ["", "| Fixtures | Suites | Effect | Reason |", "| --- | --- | --- | --- |"]
    for entry in skips.entries:
        names = [f"`{fixture_id}`" for fixture_id in entry.get("fixtures", [])]
        if "category" in entry:
            names.append(f"all of `{entry['category']}`")
        effect = EFFECTS[entry["how"]]
        reason = " ".join(entry["reason"].split()).replace("|", "\\|")
        suites = ", ".join(suite_name(language, contracts) for language in entry["languages"])
        lines.append(f"| {', '.join(names)} | {suites} | {effect} | {reason} |")
    return "\n".join(lines) + "\n"


def main(arguments: list[str]) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="action", required=True)
    run = commands.add_parser("run")
    run.add_argument("language")
    run.add_argument("--reports", type=Path)
    commands.add_parser("verify")
    commands.add_parser("table")
    # argparse treats a `--` in front of a sub-command's arguments differently between Python versions. ~keep
    split = arguments.index("--") if "--" in arguments else len(arguments)
    options, command = parser.parse_args(arguments[:split]), arguments[split + 1 :]
    if options.action == "run" and not command:
        parser.error("`run` needs a command after `--`")

    try:
        if options.action == "run":
            return run_suite(options.language, command, options.reports)
        skips = SkipList.load(REPO_ROOT / "fixtures")
        if options.action == "table":
            sys.stdout.write(render_table(skips, contract_suites(REPO_ROOT)))
        print_problems("skips.toml", skips.problems)
        return int(bool(skips.problems))
    except CountError as error:
        print_problems(options.action, [str(error)])
        return TOOLCHAIN_MISSING


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
