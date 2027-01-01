"""Check that every e2e suite fails without the feature it is about (ADR 0034).

For each fixture category, `crates/spikard-e2e-http` renders the harness with the registration that the
category is about left out: the CORS block of the `cors` routes, the schemas of the `json_bodies` routes, and
so on. This script runs the category's tests against that variant. If no test that passed before fails now,
the category tests nothing.

    mutation_check.py plan --output FILE
        List every pair of a binding and a fixture category, and whether there is something to remove.
    mutation_check.py run LANGUAGE --output FILE [--replay CATEGORY]
        Run the suite of one binding as generated, then once for each category against its variant. The
        generated harness is put back at the end.
    mutation_check.py report --plan FILE --results DIRECTORY --commit SHA --date DATE [--output FILE] [--summary FILE]
        Combine the results of every binding into one table. docs_support_matrix.py reads the output file.

`run` and `report` exit 1 if a category stayed green, if a variant could not be judged, or if the pairs do
not match the fixture tree. `--replay` gives one category handlers that return the expected response, which is
what the check exists to catch: that run must fail. Use a category whose registration is a middleware or a
schema, for example `body_limits`.

Run it from any directory, after `mise run e2e:generate`, with the toolchain of the binding installed.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import tomllib
import xml.etree.ElementTree as ET
from collections import Counter
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator, Sequence

REPO_ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO_ROOT / "crates/spikard-e2e-http/scripts"))

from suite_counts import SkipList  # noqa: E402

GENERATOR = (
    "cargo",
    "run",
    "--release",
    "--locked",
    "--quiet",
    "-p",
    "spikard-e2e-http",
    "--bin",
    "e2e-mutation",
    "--",
)
SUITE_TIMEOUT_SECONDS = 1800
KILL_TIMEOUT_SECONDS = 5

RED = "turned red"
GREEN = "still green"
NOT_APPLICABLE = "not applicable"
ERROR = "error"

type Pair = tuple[str, str]
type Outcomes = dict[tuple[str, str], bool]
"""Whether each test passed, by category and test name. Skipped tests are left out."""


class MutationError(Exception):
    """The check cannot judge a suite."""


@dataclass(frozen=True)
class Planned:
    """What the generator says about one pair."""

    language: str
    category: str
    removes: list[str]
    not_driven: list[str]
    fixtures: list[str]
    not_applicable: str | None

    @property
    def pair(self) -> Pair:
        """The binding and the category."""
        return self.language, self.category


@dataclass(frozen=True)
class Row:
    """The verdict on one pair."""

    language: str
    category: str
    status: str
    detail: str
    removes: list[str] = field(default_factory=list)
    not_driven: list[str] = field(default_factory=list)
    """What the category is also about, but the harness cannot register. The verdict does not cover it."""

    @property
    def pair(self) -> Pair:
        """The binding and the category."""
        return self.language, self.category


# ---- Suites ------------------------------------------------------------------------------------


def pascal(category: str) -> str:
    """Spell a category the way alef names a test class."""
    return "".join(part.capitalize() for part in category.split("_"))


class Names:
    """Finds the category of a test from the name of its file, class or module."""

    def __init__(self, categories: Sequence[str]) -> None:
        """Remember every spelling of each category."""
        self._categories = {spelling: name for name in categories for spelling in (name, pascal(name))}

    def find(self, text: str, prefix: str = "", suffix: str = "") -> str | None:
        """Return the category that `text` spells between a prefix and a suffix."""
        if not text.startswith(prefix) or not text.endswith(suffix):
            return None
        return self._categories.get(text.removeprefix(prefix).removesuffix(suffix))


def merge(results: Iterator[tuple[str | None, str, bool]]) -> Outcomes:
    """Collect test results. Tests that share a name count as one, which passes if all of them do."""
    outcomes: Outcomes = {}
    for category, name, passed in results:
        if category is not None:
            outcomes[category, name] = passed and outcomes.get((category, name), True)
    return outcomes


def read_junit(directory: Path, category_of: Callable[[str], str | None]) -> Outcomes:
    """Read the test cases of every JUnit report in a directory."""

    def results() -> Iterator[tuple[str | None, str, bool]]:
        for path in sorted(directory.rglob("*.xml")):
            for case in ET.parse(path).getroot().iter("testcase"):  # noqa: S314
                if case.find("skipped") is None:
                    passed = case.find("failure") is None and case.find("error") is None
                    yield category_of(case.get("classname", "")), case.get("name", ""), passed

    return merge(results())


def read_trx(directory: Path, names: Names) -> Outcomes:
    """Read the reports of `dotnet test --logger trx`, whose test names start with the namespace and the class."""

    def results() -> Iterator[tuple[str | None, str, bool]]:
        for path in sorted(directory.rglob("*.trx")):
            for result in ET.parse(path).getroot().iter():  # noqa: S314
                if result.tag.endswith("}UnitTestResult") and result.get("outcome") != "NotExecuted":
                    name = result.get("testName", "")
                    test_class = name.partition("(")[0].rpartition(".")[0].rpartition(".")[2]
                    yield names.find(test_class, suffix="Tests"), name, result.get("outcome") == "Passed"

    return merge(results())


def read_rspec(directory: Path, names: Names) -> Outcomes:
    """Read the report of `rspec --format json`."""
    return merge(
        (
            names.find(Path(example["file_path"]).name, suffix="_spec.rb"),
            example["full_description"],
            example["status"] == "passed",
        )
        for path in sorted(directory.glob("*.json"))
        for example in json.loads(path.read_text(encoding="utf-8"))["examples"]
        if example["status"] != "pending"
    )


def read_exunit(output: str, names: Names) -> Outcomes:
    """Read the output of `mix test --trace`, which names each module and then its tests."""
    failed = {
        (match["module"], match["name"])
        for match in re.finditer(r"^\s+\d+\) (?P<name>test .+) \((?P<module>[\w.]+)\)$", output, flags=re.MULTILINE)
    }

    def results() -> Iterator[tuple[str | None, str, bool]]:
        module = ""
        for line in re.split(r"[\r\n]+", output):
            if heading := re.fullmatch(r"([\w.]+) \[.+\.exs\]", line):
                module = heading[1]
            elif test := re.fullmatch(r"\s*\* (test .+) \([\d.]+ms\) \[L#\d+\]", line):
                category = names.find(module.rpartition(".")[2], suffix="Test")
                yield category, test[1], (module, test[1]) not in failed

    return merge(results())


def read_go(output: str, functions: dict[str, str]) -> Outcomes:
    """Read the verdicts that `go test -v` prints for top-level tests."""
    return merge(
        (functions.get(match[2]), match[2], match[1] == "PASS")
        for match in re.finditer(r"^--- (PASS|FAIL): (Test\w+) \(", output, flags=re.MULTILINE)
    )


def read_xctest(output: str, names: Names) -> Outcomes:
    """Read the verdicts of `swift test`, which macOS and Linux spell differently."""
    pattern = r"Test Case '(?:-\[)?(?:\w+\.)?(\w+)[ .](\w+)\]?' (passed|failed)"
    return merge(
        (names.find(match[1], suffix="Tests"), match[2], match[3] == "passed") for match in re.finditer(pattern, output)
    )


@dataclass(frozen=True)
class Execution:
    """One run of a suite, limited to some categories."""

    root: Path
    reports: Path
    categories: tuple[str, ...]
    names: Names

    def files(self, directory: str, pattern: str) -> list[str]:
        """Return the test file of each category, relative to the directory the runner starts in."""
        paths = [pattern.format(category) for category in self.categories]
        missing = [path for path in paths if not (self.root / directory / path).is_file()]
        if missing:
            message = f"no generated tests at {directory}/{missing[0]}"
            raise MutationError(message)
        return paths

    def go_functions(self) -> dict[str, str]:
        """Map each Go test function to its category."""
        return {
            function: category
            for category, path in zip(self.categories, self.files("e2e/go", "{}_test.go"), strict=True)
            for function in re.findall(
                r"^func (Test\w+)\(", (self.root / "e2e/go" / path).read_text(encoding="utf-8"), flags=re.MULTILINE
            )
        }


@dataclass(frozen=True)
class Suite:
    """How to run some categories of a binding's suite, and how to read the result."""

    directory: str
    command: Callable[[Execution], list[str]]
    read: Callable[[Execution, str], Outcomes]
    setup: tuple[tuple[str, ...], ...] = ()
    build: tuple[str, ...] | None = None
    environment: dict[str, str] = field(default_factory=dict)
    reports: str | None = None
    """Where the runner always writes its reports, if it takes no path."""


# The commands match `[crates.test.<language>]` in alef.toml, limited to the tests of some categories. ~keep
SUITES: dict[str, Suite] = {
    "python": Suite(
        directory=".",
        command=lambda run: [
            *("uv", "run", "pytest", f"--junitxml={run.reports}/python.xml"),
            *run.files(".", "e2e/python/tests/test_{}.py"),
        ],
        read=lambda run, _: read_junit(
            run.reports, lambda name: run.names.find(name.rpartition(".")[2], prefix="test_")
        ),
    ),
    "node": Suite(
        directory="e2e/node",
        command=lambda run: [
            *("pnpm", "exec", "vitest", "run", "--config", "vitest.config.ts"),
            *("--reporter", "dot", "--reporter", "junit", f"--outputFile.junit={run.reports}/node.xml"),
            *run.files("e2e/node", "tests/{}.test.ts"),
        ],
        read=lambda run, _: read_junit(run.reports, lambda name: run.names.find(Path(name).name, suffix=".test.ts")),
    ),
    "ruby": Suite(
        directory="e2e/ruby",
        setup=(("bundle", "install", "--quiet"),),
        command=lambda run: [
            *("bundle", "exec", "rspec", "--format", "progress"),
            *("--format", "json", "--out", f"{run.reports}/ruby.json"),
            *run.files("e2e/ruby", "spec/{}_spec.rb"),
        ],
        read=lambda run, _: read_rspec(run.reports, run.names),
    ),
    "php": Suite(
        directory="e2e/php",
        setup=(
            ("composer", "install", "--no-interaction", "--quiet"),
            ("composer", "install", "--working-dir=../../packages/php", "--no-interaction", "--quiet"),
        ),
        command=lambda run: [
            *("php", "run_tests.php", "--log-junit", f"{run.reports}/php.xml"),
            *("--filter", rf"/\\({'|'.join(f'{pascal(category)}Test' for category in run.categories)})::/"),
        ],
        read=lambda run, _: read_junit(
            run.reports, lambda name: run.names.find(name.rpartition(".")[2], suffix="Test")
        ),
    ),
    "elixir": Suite(
        directory="e2e/elixir",
        setup=(("mix", "deps.get"), ("mix", "deps.compile")),
        environment={"MIX_ENV": "test", "RUSTLER_PRECOMPILED_FORCE_BUILD_ALL": "1"},
        command=lambda run: ["mix", "test", "--trace", *run.files("e2e/elixir", "test/{}_test.exs")],
        read=lambda run, output: read_exunit(output, run.names),
    ),
    "go": Suite(
        directory="e2e/go",
        build=("go", "build", "-o", "cmd/harness/harness", "./cmd/harness/"),
        command=lambda run: [
            *("go", "test", "./...", "-count=1", "-v"),
            *("-run", f"^({'|'.join(sorted(run.go_functions()))})$"),
        ],
        read=lambda run, output: read_go(output, run.go_functions()),
    ),
    "java": Suite(
        directory="e2e/java",
        reports="target/surefire-reports",
        command=lambda run: [
            *("mvn", "test", "-q"),
            f"-Dtest={','.join(f'{pascal(category)}Test' for category in run.categories)}",
        ],
        read=lambda run, _: read_junit(
            run.reports, lambda name: run.names.find(name.rpartition(".")[2], suffix="Test")
        ),
    ),
    "kotlin": Suite(
        directory="e2e/kotlin",
        reports="build/test-results",
        command=lambda run: [
            *("gradle", "test", "--no-daemon"),
            *(part for category in run.categories for part in ("--tests", f"dev.spikard.e2e.{pascal(category)}Test")),
        ],
        read=lambda run, _: read_junit(
            run.reports, lambda name: run.names.find(name.rpartition(".")[2], suffix="Test")
        ),
    ),
    "csharp": Suite(
        directory="e2e/csharp",
        command=lambda run: [
            *("dotnet", "test", "-p:NuGetAudit=false", "--logger", "trx", "--results-directory", str(run.reports)),
            *("--filter", "|".join(f"FullyQualifiedName~.{pascal(category)}Tests." for category in run.categories)),
        ],
        read=lambda run, _: read_trx(run.reports, run.names),
    ),
    "swift": Suite(
        directory="e2e/swift_e2e",
        environment={"CLANG_MODULE_CACHE_PATH": ".build/clang-module-cache"},
        command=lambda run: [
            *("swift", "test", "--filter"),
            rf"\.({'|'.join(f'{pascal(category)}Tests' for category in run.categories)})/",
        ],
        read=lambda run, output: read_xctest(output, run.names),
    ),
}


def kill_group(group: int) -> None:
    """Kill every process of a group, and wait until they have released their ports."""
    deadline = time.monotonic() + KILL_TIMEOUT_SECONDS
    # No process is left when the signal finds none. macOS reports a group of finished ones as a permission error. ~keep
    with contextlib.suppress(ProcessLookupError, PermissionError):
        while time.monotonic() < deadline:
            os.killpg(group, signal.SIGKILL)
            time.sleep(0.05)


def execute(command: Sequence[str], directory: Path, environment: dict[str, str]) -> tuple[int, str]:
    """Run a command, show its output, and return its status and its output without colours.

    No process that the command started survives it. The suites start their harness on a fixed port, so one that
    is left over would answer the tests of the next variant.
    """
    # The suites start their own harness unless SUT_URL names one that runs already. ~keep
    inherited = {name: value for name, value in os.environ.items() if name not in {"SUT_URL", "MOCK_SERVER_URL"}}
    try:
        process = subprocess.Popen(
            command,
            cwd=directory,
            env={**inherited, **environment},
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            encoding="utf-8",
            errors="replace",
            start_new_session=True,
        )
    except FileNotFoundError:
        message = f"`{command[0]}` is not installed"
        raise MutationError(message) from None
    with process:
        try:
            output, _ = process.communicate(timeout=SUITE_TIMEOUT_SECONDS)
        except subprocess.TimeoutExpired:
            message = f"`{command[0]}` did not finish within {SUITE_TIMEOUT_SECONDS} seconds"
            raise MutationError(message) from None
        finally:
            kill_group(process.pid)
    sys.stdout.write(output)
    sys.stdout.flush()
    return process.returncode, re.sub(r"\x1b\[[0-9;]*m", "", output)


def require(command: Sequence[str], directory: Path, environment: dict[str, str]) -> None:
    """Run a command that has to succeed."""
    status, _ = execute(command, directory, environment)
    if status:
        message = f"`{' '.join(command)}` exited with status {status}"
        raise MutationError(message)


# ---- Generator ---------------------------------------------------------------------------------


def ask_generator(root: Path, *arguments: str) -> object:
    """Run the generator and parse the JSON it prints."""
    try:
        result = subprocess.run([*GENERATOR, *arguments], cwd=root, stdout=subprocess.PIPE, text=True, check=False)
    except FileNotFoundError:
        message = f"`{GENERATOR[0]}` is not installed"
        raise MutationError(message) from None
    if result.returncode:
        message = f"the generator failed for `{' '.join(arguments)}`"
        raise MutationError(message)
    return json.loads(result.stdout)


def load_plan(root: Path, languages: Sequence[str]) -> list[Planned]:
    """Ask the generator about every category for some languages."""
    return [Planned(**entry) for entry in ask_generator(root, "plan", *languages)]


def variant(root: Path, language: str, remove: str | None, replay: str | None) -> dict[Path, str]:
    """Render the harness files that differ from the generated ones."""
    options = [
        argument
        for flag, category in (("--remove", remove), ("--replay", replay))
        if category is not None
        for argument in (flag, category)
    ]
    if not options:
        return {}
    files = ask_generator(root, "variant", language, *options)
    return {root / path: content for path, content in files.items()}


@contextlib.contextmanager
def replaced(files: dict[Path, str]) -> Iterator[None]:
    """Replace files for as long as the context is open."""
    originals = {path: path.read_bytes() for path in files}
    try:
        for path, content in files.items():
            path.write_text(content, encoding="utf-8")
        yield
    finally:
        for path, content in originals.items():
            path.write_bytes(content)


# ---- Checking one binding ----------------------------------------------------------------------


@dataclass(frozen=True)
class Runner:
    """Runs one binding's suite against a harness variant."""

    root: Path
    language: str
    categories: tuple[str, ...]
    replay: str | None = None

    def prepare(self) -> None:
        """Build the binding, with the command that alef runs before the suite."""
        suite = SUITES[self.language]
        config = tomllib.loads((self.root / "alef.toml").read_text(encoding="utf-8"))
        before = config["crates"][0]["test"][self.language].get("before")
        if before:
            require(["bash", "-c", before], self.root, {})
        for command in suite.setup:
            require(command, self.root / suite.directory, suite.environment)

    def outcomes(self, categories: Sequence[str], remove: str | None) -> Outcomes:
        """Run some categories against the harness without the registration of one of them."""
        suite = SUITES[self.language]
        directory = self.root / suite.directory
        with (
            replaced(variant(self.root, self.language, remove, self.replay)),
            tempfile.TemporaryDirectory(prefix=f"spikard-mutation-{self.language}-") as scratch,
        ):
            reports = directory / suite.reports if suite.reports else Path(scratch)
            for stale in reports.rglob("*.xml"):
                stale.unlink()
            run = Execution(self.root, reports, tuple(categories), Names(self.categories))
            if suite.build:
                require(suite.build, directory, suite.environment)
            _, output = execute(suite.command(run), directory, suite.environment)
            return suite.read(run, output)


def passing(outcomes: Outcomes, category: str) -> set[str]:
    """Return the tests of a category that passed."""
    return {name for (own, name), passed in outcomes.items() if own == category and passed}


def choose_control(baseline: Outcomes, category: str) -> str:
    """Pick the category that shows whether a variant still serves the other routes."""
    counts = Counter(own for (own, _), passed in baseline.items() if passed and own != category)
    if not counts:
        message = "no other category has a passing test, so a harness that does not start would look like a failure"
        raise MutationError(message)
    return min(counts, key=lambda name: (-counts[name], name))


def judge(planned: Planned, baseline: Outcomes, runner: Runner) -> Row:
    """Run one category against its variant and compare the tests that passed before."""
    language, category = planned.pair
    before = passing(baseline, category)
    if not before:
        message = "no test of this category passes against the generated harness, so none can turn red"
        raise MutationError(message)
    control = choose_control(baseline, category)
    after = runner.outcomes([category, control], category)

    lost = sorted(passing(baseline, control) - passing(after, control))
    if lost:
        message = f"the variant is unusable: {len(lost)} test(s) of `{control}` no longer pass, for example `{lost[0]}`"
        raise MutationError(message)
    absent = sorted(before - {name for own, name in after if own == category})
    if absent:
        message = f"{len(absent)} test(s) did not run against the variant, for example `{absent[0]}`"
        raise MutationError(message)

    failed = before - passing(after, category)
    detail = f"{len(failed)} of {len(before)} passing test(s) failed"
    return Row(language, category, RED if failed else GREEN, detail, planned.removes, planned.not_driven)


def check_language(plan: Sequence[Planned], runner: Runner) -> list[Row]:
    """Judge every category of one binding."""
    applicable = [planned for planned in plan if planned.not_applicable is None]
    rows = [
        Row(planned.language, planned.category, NOT_APPLICABLE, planned.not_applicable)
        for planned in plan
        if planned.not_applicable is not None
    ]
    if not applicable:
        return rows
    try:
        runner.prepare()
        baseline = runner.outcomes([planned.category for planned in applicable], None)
        if not any(baseline.values()):
            message = "no test passes against the generated harness: the binding or its suite did not build or start"
            raise MutationError(message)
    except MutationError as error:
        return rows + [
            Row(planned.language, planned.category, ERROR, str(error), planned.removes, planned.not_driven)
            for planned in applicable
        ]
    for planned in applicable:
        sys.stdout.write(f"\n==== {planned.language}/{planned.category} without {', '.join(planned.removes)}\n")
        sys.stdout.flush()
        try:
            rows.append(judge(planned, baseline, runner))
        except (MutationError, ET.ParseError, json.JSONDecodeError) as error:
            rows.append(Row(*planned.pair, ERROR, str(error), planned.removes, planned.not_driven))
    return rows


# ---- Combining the bindings --------------------------------------------------------------------


@dataclass(frozen=True)
class Tree:
    """The bindings and the categories that the fixture tree has."""

    languages: tuple[str, ...]
    categories: tuple[str, ...]

    @classmethod
    def load(cls, root: Path) -> Tree:
        """Read the fixtures and the list of suites next to them, without the generator."""
        skips = SkipList.load(root / "fixtures")
        return cls(tuple(skips.languages), tuple(sorted({fixture.category for fixture in skips.fixtures})))

    def pairs(self, languages: Sequence[str] | None = None) -> set[Pair]:
        """Every pair of a binding and a category."""
        return {(language, category) for language in languages or self.languages for category in self.categories}


def _spell(pairs: set[Pair]) -> str:
    return ", ".join(f"{language}/{category}" for language, category in sorted(pairs))


def find_problems(expected: set[Pair], plan: Sequence[Planned], rows: Sequence[Row]) -> list[str]:
    """Return every reason why the check does not pass."""
    problems = []
    if not expected:
        problems.append("the fixture tree has no pair of a binding and a category")
    planned = {entry.pair for entry in plan}
    if planned != expected or len(plan) != len(expected):
        problems.append(
            f"the generator planned {len(plan)} pair(s), but the fixture tree has {len(expected)}: "
            f"{_spell(planned ^ expected) or 'one is listed twice'}"
        )
    listed = Counter(row.pair for row in rows)
    if listed.keys() != expected or listed.total() != len(expected):
        twice = {pair for pair, count in listed.items() if count > 1}
        problems.append(
            f"the results list {listed.total()} pair(s), but the fixture tree has {len(expected)}: "
            f"{_spell((listed.keys() ^ expected) | twice)}"
        )

    due = {entry.pair for entry in plan if entry.not_applicable is None}
    ran = {row.pair for row in rows if row.status in {RED, GREEN}}
    if not due:
        problems.append("no pair has a registration to remove")
    if ran != due:
        problems.append(f"{len(ran)} pair(s) ran, but {len(due)} are due: {_spell(ran ^ due)}")
    problems += [
        f"{row.language}/{row.category} stayed green without {', '.join(row.removes)}: its tests prove nothing"
        for row in rows
        if row.status == GREEN
    ]
    problems += [
        f"{row.language}/{row.category} could not be judged: {row.detail}" for row in rows if row.status == ERROR
    ]
    return problems


def _detail(row: Row) -> str:
    detail = row.detail
    if row.not_driven:
        detail += f"; not checked, because the harness cannot register it: {', '.join(row.not_driven)}"
    return " ".join(detail.split()).replace("|", "\\|")


def render_summary(rows: Sequence[Row], expected: int, problems: Sequence[str]) -> str:
    """Render the results as Markdown: one row for each category, and the reasons below."""
    symbols = {RED: "turned red", GREEN: "**still green**", NOT_APPLICABLE: "not applicable", ERROR: "**error**"}
    counts = Counter(row.status for row in rows)
    status = {row.pair: symbols[row.status] for row in rows}
    languages = list(dict.fromkeys(row.language for row in rows))
    lines = [
        "# Mutation check",
        "",
        "Each cell says what the binding's tests did when the feature was removed from the harness.",
        "The details name what was removed, and what the check does not cover.",
        "",
        f"{len(rows)} of {expected} pairs listed, {counts[RED] + counts[GREEN]} run: "
        + ", ".join(f"{counts[name]} {name}" for name in symbols),
        "",
        f"| Category | {' | '.join(languages)} |",
        f"| --- |{' --- |' * len(languages)}",
    ]
    lines += [
        f"| {category} | {' | '.join(status.get((language, category), 'missing') for language in languages)} |"
        for category in sorted({row.category for row in rows})
    ]
    if problems:
        lines += ["", "## Problems", "", *(f"- {problem}" for problem in problems)]
    lines += ["", "<details><summary>Details</summary>", "", "| Pair | Result | Removed | Detail |"]
    lines += ["| --- | --- | --- | --- |"]
    lines += [
        f"| {row.language}/{row.category} | {row.status} | {', '.join(row.removes)} | {_detail(row)} |"
        for row in sorted(rows, key=lambda row: row.pair)
    ]
    return "\n".join([*lines, "", "</details>", ""])


def write_rows(path: Path, rows: Sequence[Row]) -> None:
    """Write one JSON object for each pair, with the fields of `Row`."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps([asdict(row) for row in rows], indent=2) + "\n", encoding="utf-8")


def finish(problems: Sequence[str]) -> int:
    """Print the problems and return the exit status."""
    for problem in problems:
        sys.stderr.write(f"::error::{problem}\n")
    return int(bool(problems))


def plan_command(options: argparse.Namespace, root: Path) -> int:
    """List every pair."""
    plan = load_plan(root, Tree.load(root).languages)
    options.output.parent.mkdir(parents=True, exist_ok=True)
    options.output.write_text(json.dumps([asdict(entry) for entry in plan], indent=2) + "\n", encoding="utf-8")
    return 0


def run_command(options: argparse.Namespace, root: Path) -> int:
    """Check one binding."""
    tree = Tree.load(root)
    if options.replay is not None and options.replay not in tree.categories:
        message = f"there is no category `{options.replay}`"
        raise MutationError(message)
    plan = load_plan(root, [options.language])
    rows = check_language(plan, Runner(root, options.language, tree.categories, options.replay))
    write_rows(options.output, rows)
    problems = find_problems(tree.pairs([options.language]), plan, rows)
    sys.stdout.write(render_summary(rows, len(tree.categories), problems))
    return finish(problems)


def report_command(options: argparse.Namespace, root: Path) -> int:
    """Combine the bindings."""
    expected = Tree.load(root).pairs()
    plan = [Planned(**entry) for entry in json.loads(options.plan.read_text(encoding="utf-8"))]
    rows = [
        Row(**entry)
        for path in sorted(options.results.rglob("*.json"))
        for entry in json.loads(path.read_text(encoding="utf-8"))
    ]
    # Nothing runs for a contract suite, so no result file has its rows. ~keep
    rows += [
        Row(entry.language, entry.category, NOT_APPLICABLE, entry.not_applicable)
        for entry in plan
        if entry.language not in SUITES and entry.not_applicable is not None
    ]
    order = {language: index for index, language in enumerate(dict.fromkeys(entry.language for entry in plan))}
    rows.sort(key=lambda row: (order.get(row.language, len(order)), row.category))
    problems = find_problems(expected, plan, rows)
    summary = render_summary(rows, len(expected), problems)
    if options.output:
        content = {"commit": options.commit, "date": options.date, "rows": [asdict(row) for row in rows]}
        options.output.parent.mkdir(parents=True, exist_ok=True)
        options.output.write_text(json.dumps(content, indent=2) + "\n", encoding="utf-8")
    if options.summary:
        with options.summary.open("a", encoding="utf-8") as stream:
            stream.write(summary)
    sys.stdout.write(summary)
    return finish(problems)


def main(arguments: Sequence[str], root: Path = REPO_ROOT) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="action", required=True)
    plan = commands.add_parser("plan")
    plan.add_argument("--output", type=Path, required=True)
    run = commands.add_parser("run")
    run.add_argument("language", choices=sorted(SUITES))
    run.add_argument("--output", type=Path, required=True)
    run.add_argument("--replay", metavar="CATEGORY")
    report = commands.add_parser("report")
    report.add_argument("--plan", type=Path, required=True)
    report.add_argument("--results", type=Path, required=True)
    report.add_argument("--commit", required=True, help="commit the suites ran on")
    report.add_argument("--date", required=True, help="date of the run")
    report.add_argument("--output", type=Path)
    report.add_argument("--summary", type=Path)
    options = parser.parse_args(arguments)
    try:
        return {"plan": plan_command, "run": run_command, "report": report_command}[options.action](options, root)
    except MutationError as error:
        return finish([str(error)])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
