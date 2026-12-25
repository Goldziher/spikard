"""Checks docs/concepts/handler-api.md against the binding templates and the package manifests.

The page marks each name as available or planned. A name is available when every binding defines it, which
EVIDENCE decides from the templates that the bindings are generated from. The page and the code therefore change
together: a name that lands fails here until its row says so. Whether a name works is for the package tests.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PAGE = ROOT / "docs/concepts/handler-api.md"
TEMPLATES = ROOT / "crates/spikard-alef-ext/src/templates"
BINDINGS = {"Python": "pyo3", "Node": "napi", "Ruby": "magnus", "PHP": "php", "Elixir": "rustler"}

AVAILABLE = "available"
PLANNED = re.compile(r"planned \(\[#(\d+)\]\(https://github\.com/Goldziher/spikard/issues/(\d+)\)\)")
NO_FEATURE = "none"

# One pattern for each binding in the order of BINDINGS, or None where the binding has no such feature. ~keep
EVIDENCE: dict[str, tuple[str | None, ...]] = {
    "GET route": (
        r"def get\(\s*self, path: str",
        r"^  get\(path, options, handler\)",
        r"def get\(path",
        r"function get\(string \$path, callable \$handler",
        r"def \{\{ verb \}\}\(.*path, handler",
    ),
    "Declared body": (
        r"class Body\(",
        r"^\s+body\?: ",
        r"def post\(path, body: nil",
        r"function post\(string \$path, callable \$handler, \?string \$body",
        r"def \{\{ verb \}\}\(.*path, handler, opts",
    ),
    "Any method": (
        r"def route\(\s*self, method: str, path: str",
        r"^  route\(method, path",
        r"def route\(method, path",
        r"function route\(string \$method, string \$path, callable \$handler",
        r"def route\(.*method, path, handler",
    ),
    "Route middleware": (
        r"def get\([^)]*middleware: ",
        r"^\s+middleware\?: ",
        r"def get\([^)]*middleware: nil",
        r"function get\([^)]*array \$middleware",
        r"def \{\{ verb \}\}\(.*path, handler, opts",
    ),
    "Server configuration": (
        r"def __init__\(\s*self, config: ServerConfig \| None = None",
        r"^  constructor\(options",
        r"def initialize\(config: nil",
        r"function __construct\(\?ServerConfig \$config",
        r"def new\(opts",
    ),
    "Request object": (
        r"^class Request\b",
        r"interface (Typed)?Request\b",
        r"^\s*class Request\b",
        r"^\s*(final |readonly )*class Request\b",
        r"defmodule Spikard\.Request do",
    ),
    "Path and query": (
        r"def path_params\(self",
        r"^\s+(readonly )?params: ",
        r"attr_reader.*:path_params|def path_params\b",
        r"function pathParams\(",
        r"path_params: %\{\}|defstruct [^\]]*:path_params",
    ),
    "Headers and cookies": (
        r"def cookies\(self",
        r"^\s+(readonly )?cookies: ",
        r"attr_reader.*:cookies|def cookies\b",
        r"function cookies\(",
        r"cookies: %\{\}|defstruct [^\]]*:cookies",
    ),
    "Parsed body": (
        r"def body\(self",
        r"^\s+(readonly )?body: B",
        r"def body\b",
        r"function body\(",
        r"def body\(",
    ),
    "Raw body": (
        r"def raw_body\(self",
        r"^\s+(readonly )?rawBody: Buffer",
        r"def raw_body\b",
        r"function rawBody\(",
        r"raw_body: nil|defstruct [^\]]*:raw_body",
    ),
    "Response": (
        r"^class Response\b",
        r"export (declare )?class Response\b",
        r"^\s*class Response\b",
        r"^\s*(final |readonly )*class Response\b",
        r"defmodule Spikard\.Response do",
    ),
    "Lifecycle hook": (r"def on_request\(", r"^  onRequest\(", r"def on_request\b", None, None),
    "Dependency": (r"def provide\(", r"^  provide\(", r"def provide\(", None, None),
    "SSE route": (r"def sse\(\s*self, path", r"^  sse\(path", r"def sse\(path", None, None),
    "WebSocket route": (
        r"def websocket\(\s*self, path",
        r"^  websocket\(path",
        r"def websocket\(path",
        None,
        None,
    ),
    "Startup and shutdown": (
        r"def on_startup\(",
        r"^  onStartup\(",
        r"def on_startup\b",
        r"function onStartup\(",
        r"def on_startup\(",
    ),
    "Start without blocking": (
        r"def start\(self",
        r"^  (async )?start\(",
        r"def start\b",
        r"function start\(",
        r"def start_link\(",
    ),
    "Run until stopped": (
        r"def run\(self",
        r"^  (async )?run\(",
        r"def run\b",
        r"function run\(",
        r"def run\(",
    ),
    "Test client": (
        r"def from_app\(",
        r"static (async )?fromApp\(",
        r"def self\.from_app\(",
        r"function fromApp\(",
        r"def from_app\(",
    ),
}

# The manifests of each binding and the pattern of the minimum runtime in them. ~keep
MANIFESTS = {
    "Python": (r'^requires-python = ">=([\d.]+)"', ("packages/python/pyproject.toml",)),
    "Node": (r'"node": ">= ?([\d.]+)"', ("crates/spikard-node/package.json",)),
    "Ruby": (r'required_ruby_version = ">= (\d+\.\d+)(?:\.0)?"', ("packages/ruby/spikard.gemspec",)),
    "PHP": (r'"php": ">=([\d.]+)"', ("composer.json", "packages/php/composer.json")),
    "Elixir": (r'elixir: "~> ([\d.]+)"', ("packages/elixir/mix.exs",)),
}


def read_table(page: str, heading: str) -> list[dict[str, str]]:
    """Return the rows of the first table below ``heading``."""
    _, found, section = page.partition(f"\n{heading}\n")
    if not found:
        raise ValueError(f"the page has no heading {heading!r}")
    lines = re.split(r"\n#+ ", section)[0].splitlines()
    rows = [[cell.strip() for cell in line.strip("| ").split(" | ")] for line in lines if line.startswith("|")]
    if len(rows) < 3:
        raise ValueError(f"the table below {heading!r} has no rows")
    return [dict(zip(rows[0], row, strict=True)) for row in rows[2:]]


def read_sources() -> dict[str, str]:
    """Return the templates of each binding as one text."""
    sources = {}
    for binding, directory in BINDINGS.items():
        files = sorted((TEMPLATES / directory).rglob("*.jinja"))
        if not files:
            raise ValueError(f"no template for {binding} in {directory}")
        sources[binding] = "\n".join(file.read_text(encoding="utf-8") for file in files)
    return sources


def missing_bindings(concept: str, sources: dict[str, str]) -> list[str]:
    """Return the bindings that should define ``concept`` and do not."""
    patterns = zip(BINDINGS, EVIDENCE[concept], strict=True)
    return [name for name, pattern in patterns if pattern and not re.search(pattern, sources[name], re.MULTILINE)]


def status_problems(rows: list[dict[str, str]], sources: dict[str, str]) -> list[str]:
    """Return what is wrong with the statuses and the cells of the table of names."""
    problems = []
    for row in rows:
        concept, status = row["Concept"], row["Status"]
        missing = missing_bindings(concept, sources)
        planned = PLANNED.fullmatch(status)
        if status != AVAILABLE and (planned is None or planned[1] != planned[2]):
            problems.append(f"{concept}: invalid status {status!r}")
        elif status == AVAILABLE and missing:
            problems.append(f"{concept}: marked available, but not found in {', '.join(missing)}")
        elif status != AVAILABLE and not missing:
            problems.append(f"{concept}: found in every binding, so mark it available")
        for name, pattern in zip(BINDINGS, EVIDENCE[concept], strict=True):
            if not row[name] or (row[name] == NO_FEATURE) != (pattern is None):
                problems.append(f"{concept}: wrong cell for {name}: {row[name]!r}")
    return problems


def runtime_problems(rows: list[dict[str, str]], root: Path) -> list[str]:
    """Return the bindings whose documented minimum runtime differs from a manifest."""
    problems = []
    for row in rows:
        pattern, manifests = MANIFESTS[row["Binding"]]
        if row["Manifest"] != ", ".join(f"`{manifest}`" for manifest in manifests):
            problems.append(f"{row['Binding']}: wrong manifests {row['Manifest']}")
        for manifest in manifests:
            versions = re.findall(pattern, (root / manifest).read_text(encoding="utf-8"), re.MULTILINE)
            if versions != [row["Minimum"]]:
                problems.append(f"{manifest}: has {versions}, the page has {row['Minimum']}")
    return problems


class TestHandlerApiPage(unittest.TestCase):
    """The page agrees with the tree, and each check can fail."""

    def setUp(self) -> None:
        """Read the page once for each test."""
        self.page = PAGE.read_text(encoding="utf-8")
        self.names = read_table(self.page, "## Names")
        self.runtimes = read_table(self.page, "## Minimum runtimes")

    def test_the_table_of_names_has_one_row_per_concept_and_one_column_per_binding(self) -> None:
        """Issue #231 asks for this shape."""
        assert list(self.names[0]) == ["Concept", *BINDINGS, "Status"]
        assert [row["Concept"] for row in self.names] == list(EVIDENCE)

    def test_the_statuses_agree_with_the_templates(self) -> None:
        """No row is ahead of the code or behind it."""
        assert status_problems(self.names, read_sources()) == []

    def test_only_planned_names_have_another_name_today(self) -> None:
        """A row that became available leaves the second table."""
        today = read_table(self.page, "## Names today")
        planned = {row["Concept"] for row in self.names if row["Status"] != AVAILABLE}
        assert list(today[0]) == ["Concept", *BINDINGS]
        assert {row["Concept"] for row in today} <= planned

    def test_every_rule_has_a_status(self) -> None:
        """A rule without a status would read as shipped."""
        for heading in ("## Rules", "### Methods with a body"):
            for row in read_table(self.page, heading):
                assert row["Status"] == AVAILABLE or PLANNED.fullmatch(row["Status"]), row

    def test_the_minimum_runtimes_are_those_of_the_manifests(self) -> None:
        """Every manifest states the documented version."""
        assert [row["Binding"] for row in self.runtimes] == list(BINDINGS)
        assert runtime_problems(self.runtimes, ROOT) == []

    def test_a_name_that_one_binding_lacks_cannot_be_available(self) -> None:
        """The check fails when a binding loses a name."""
        sources = read_sources()
        sources["Ruby"] = sources["Ruby"].replace("def run", "def serve")
        assert status_problems(self.names, sources) == ["Run until stopped: marked available, but not found in Ruby"]

    def test_a_name_that_every_binding_has_cannot_stay_planned(self) -> None:
        """The check fails when the last binding gains a name."""
        sources = read_sources()
        sources["Python"] += "\n    def sse(self, path: str): ..."
        sources["Node"] += "\n  sse(path, handler) {}"
        sources["Ruby"] += "\n    def sse(path, &handler)"
        assert status_problems(self.names, sources) == ["SSE route: found in every binding, so mark it available"]

    def test_another_status_and_a_link_to_another_issue_are_problems(self) -> None:
        """The status is one of two forms, and its text and link name one issue."""
        for status in ("shipped", "planned", "planned ([#1](https://github.com/Goldziher/spikard/issues/2))"):
            row = {**self.names[1], "Status": status}
            assert status_problems([row], read_sources()) == [f"{row['Concept']}: invalid status {status!r}"]

    def test_a_different_minimum_runtime_is_a_problem(self) -> None:
        """Each manifest is compared."""
        for row in self.runtimes:
            changed = {**row, "Minimum": "1.0"}
            assert len(runtime_problems([changed], ROOT)) == len(MANIFESTS[row["Binding"]][1])


if __name__ == "__main__":
    unittest.main()
