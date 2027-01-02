"""Checks docs/concepts/handler-api.md against the binding templates and the package manifests.

The page marks each name as available or planned. A name is available when every binding defines it, which
EVIDENCE decides from the templates that the bindings are generated from. The tables of names and the code
therefore change together: a name that lands fails here until its row says so. Whether a name works is for the
package tests.

The status of a DELETE body is checked against the core, Python and PHP. Every other status in the tables of rules
and of methods with a body is checked for its form only: whoever changes the behaviour updates the row.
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
NAMES: dict[str, tuple[str | None, ...]] = {
    "GET route": (
        r"def get\(\s*self, path: str",
        r"^  get\(\s*path,\s*options,\s*handler",
        r"def get\(\s*path",
        r"function get\(\s*string \$path,\s*callable \$handler",
        r"def \{\{ verb \}\}\([^)]*path,\s*handler",
    ),
    "Declared body": (
        r"class Body\(",
        r"^\s+body\?: ",
        r"def post\(\s*path,\s*body: nil",
        r"function post\(\s*string \$path,\s*callable \$handler,\s*\?string \$body",
        r"def \{\{ verb \}\}\([^)]*path,\s*handler,\s*opts",
    ),
    "Any method": (
        r"def route\(\s*self,\s*method: str,\s*path: str",
        r"^  route\(\s*method,\s*path",
        r"def route\(\s*method,\s*path",
        r"function route\(\s*string \$method,\s*string \$path,\s*callable \$handler",
        r"def route\([^)]*method,\s*path,\s*handler",
    ),
    "Route middleware": (
        r"def get\([^)]*middleware: ",
        r"^\s+middleware\?: ",
        r"def get\([^)]*middleware: nil",
        r"function get\([^)]*array \$middleware",
        r"def \{\{ verb \}\}\([^)]*path,\s*handler,\s*opts",
    ),
    "Server configuration": (
        r"def __init__\(\s*self, config: ServerConfig \| None = None",
        r"^  constructor\(options",
        r"def initialize\(\s*config: nil",
        r"function __construct\(\s*(?:(?:private|protected|public|readonly) )*\?ServerConfig \$config",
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


def middleware_option(snake: str, camel: str) -> tuple[str | None, ...]:
    """Return the evidence of one key of the middleware option."""
    return (
        rf'^\s+"{snake}"|\{{"{snake}"\}}',
        rf"^\s+{camel}\?: ",
        rf"^\s+{snake}$|\[:{snake}\]",
        rf"'{camel}' =>",
        rf"\{{:{snake}, ",
    )


ROUTE_OPTIONS: dict[str, tuple[str | None, ...]] = {
    "Declared parameters": (
        r"^class Query\(",
        r"^\s+params\?: ",
        r"%i\[key keyreq\]",
        None,
        r"\{:params, ",
    ),
    "Dependencies": (r"def provide\(", r"^\s+dependencies\?: ", r"def get\([^)]*dependencies: ", None, None),
    "CORS": middleware_option("cors", "cors"),
    "Compression": middleware_option("compression", "compression"),
    "Largest body, in bytes": middleware_option("body_limit", "bodyLimit"),
    "Timeout, in seconds": middleware_option("request_timeout", "requestTimeout"),
    "Multipart limits": middleware_option("multipart", "multipart"),
    "Stream idle timeout, in milliseconds": middleware_option("stream_idle_timeout_ms", "streamIdleTimeoutMs"),
    "Rate limit": middleware_option("rate_limit", "rateLimit"),
    "Request IDs": middleware_option("request_id", "requestId"),
    "JWT authentication": middleware_option("jwt_auth", "jwtAuth"),
    "API key authentication": middleware_option("api_key_auth", "apiKeyAuth"),
    "Authorization": middleware_option("authorization", "authorization"),
    "OpenRPC document": middleware_option("openrpc_spec", "openrpcSpec"),
}


def request_member(snake: str, camel: str) -> tuple[str | None, ...]:
    """Return the evidence of one member of the request that every binding has."""
    return (
        rf"def {snake}\(self",
        rf"^\s+(readonly )?{camel}\??: ",
        rf"^\s*class Request\b[\s\S]*?(attr_reader[^\n]*:{snake}\b|def {snake}\b)",
        rf"class Request\b[\s\S]*?function {camel}\(\)",
        rf"^\s+{snake}: (nil|%|\")|defstruct [^\]]*:{snake}\b",
    )


REQUEST: dict[str, tuple[str | None, ...]] = {
    "Method": request_member("method", "method"),
    "Path": request_member("path", "path"),
    "Route pattern": request_member("route", "route"),
    "Validated parameters": request_member("validated_params", "validatedParams"),
    "Content type": request_member("content_type", "contentType"),
    "JWT claims": request_member("claims", "claims"),
    "Request ID": request_member("request_id", "requestId"),
    "State shared with hooks": (*request_member("state", "state")[:3], None, None),
    "Resolved dependency": (
        r"def dependency\(self",
        r"^\s+(readonly )?dependencies: ",
        r"def dependency\(",
        None,
        None,
    ),
    "Cancellation": (r"def is_cancelled\(self", r"^\s+(readonly )?signal: ", r"def cancelled\?", None, None),
    "Change a header, in a hook": (r"def set_header\(", r"^\s+setHeader\(", r"def set_header\(", None, None),
    "Replace the body, in a hook": (r"def set_body\(", r"^\s+setBody\(", r"def set_body\(", None, None),
}


def response_argument(python: str, node: str, ruby: str, php: str, elixir: str) -> tuple[str | None, ...]:
    """Return the evidence of one constructor argument of the response."""
    return (
        rf"^class Response\b[\s\S]*?def __init__\([^)]*{python}: ",
        rf"interface ResponseInit\b[^}}]*\b{node}\?: ",
        rf"class Response\b[\s\S]*?def initialize\([^)]*{ruby}: ",
        rf"class Response\b[\s\S]*?function __construct\([^)]*\${php}\b",
        rf"defmodule Spikard\.Response do[\s\S]*?defstruct [\s\S]*?\b{elixir}: ",
    )


def response_constructor(name: str) -> tuple[str | None, ...]:
    """Return the evidence of one named constructor of the response."""
    return (
        rf"def {name}\(\s*cls,",
        rf"^\s+static {name}\(",
        rf"def self\.{name}\(",
        rf"static function {name}\(",
        rf"def {name}\(",
    )


RESPONSE: dict[str, tuple[str | None, ...]] = {
    "Status": response_argument("status_code", "status", "status", "status", "status"),
    "Headers": response_argument("headers", "headers", "headers", "headers", "headers"),
    "Media type": response_argument("content_type", "contentType", "content_type", "contentType", "content_type"),
    "JSON": response_constructor("json"),
    "Text": response_constructor("text"),
    "Bytes": response_constructor("bytes"),
    "Stream": (*response_constructor("stream")[:3], None, None),
}

# The heading of each table of names and the evidence for its rows. ~keep
TABLES = {
    "## Names": NAMES,
    "### Route options": ROUTE_OPTIONS,
    "### Request": REQUEST,
    "### Response": RESPONSE,
}
EVIDENCE = {concept: patterns for table in TABLES.values() for concept, patterns in table.items()}

# What reads or accepts the body of a DELETE request. Node, Ruby and Elixir accept a schema for it already. ~keep
DELETE_BODY = {
    "the server": (
        "crates/spikard-http/src/server/body_step.rs",
        r"if !expects_body && is_empty \{",
    ),
    "Python": (
        "crates/spikard-alef-ext/src/templates/pyo3/app.py.jinja",
        r"^_BODYLESS_METHODS = frozenset\((?![^)]*\"DELETE\")",
    ),
    "PHP": (
        "crates/spikard-alef-ext/src/templates/php/app.php.jinja",
        r"function delete\([^)]*\?string \$body",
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


def read_delete_sources(root: Path) -> dict[str, str]:
    """Return the text of each file that DELETE_BODY names."""
    return {name: (root / file).read_text(encoding="utf-8") for name, (file, _) in DELETE_BODY.items()}


def delete_problems(rows: list[dict[str, str]], sources: dict[str, str]) -> list[str]:
    """Return what is wrong with the status of a body on DELETE."""
    (status,) = [row["Status"] for row in rows if "DELETE" in row["Methods"] and row["Declared body"] == "accepted"]
    missing = [name for name, (_, regex) in DELETE_BODY.items() if not re.search(regex, sources[name], re.MULTILINE)]
    if status == AVAILABLE and missing:
        return [f"DELETE: marked available, but {', '.join(missing)} does not accept a body"]
    if status != AVAILABLE and not missing:
        return ["DELETE: accepted everywhere, so mark it available"]
    return []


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
        self.tables = {heading: read_table(self.page, heading) for heading in TABLES}
        self.names = self.tables["## Names"]
        self.runtimes = read_table(self.page, "## Minimum runtimes")

    def test_each_table_of_names_has_one_row_per_concept_and_one_column_per_binding(self) -> None:
        """Issue #231 asks for this shape."""
        for heading, evidence in TABLES.items():
            assert list(self.tables[heading][0]) == ["Concept", *BINDINGS, "Status"]
            assert [row["Concept"] for row in self.tables[heading]] == list(evidence)
        assert len(EVIDENCE) == sum(len(evidence) for evidence in TABLES.values())

    def test_the_statuses_agree_with_the_templates(self) -> None:
        """No row is ahead of the code or behind it."""
        sources = read_sources()
        for heading, rows in self.tables.items():
            assert status_problems(rows, sources) == [], heading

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
        link = "planned ([#237](https://github.com/Goldziher/spikard/issues/237))"
        (sse,) = [{**row, "Status": link} for row in self.names if row["Concept"] == "SSE route"]
        assert status_problems([sse], sources) == ["SSE route: found in every binding, so mark it available"]

    def test_a_php_signature_matches_on_one_line_and_on_several(self) -> None:
        """The formatter splits a long parameter list, and the constructor can promote its parameter."""
        forms = {
            "GET route": (
                "function get(string $path, callable $handler",
                "function get(\n  string $path,\n  callable $handler",
            ),
            "Declared body": (
                "function post(string $path, callable $handler, ?string $body = null",
                "function post(\n    string $path,\n    callable $handler,\n    ?string $body = null,\n",
            ),
            "Any method": (
                "function route(string $method, string $path, callable $handler",
                "function route(\n    string $method,\n    string $path,\n    callable $handler,\n",
            ),
            "Server configuration": (
                "function __construct(?ServerConfig $config = null)",
                "function __construct(private ?ServerConfig $config = null)",
                "function __construct(\n    private readonly ?ServerConfig $config = null,\n)",
            ),
        }
        for concept, texts in forms.items():
            for text in texts:
                assert "PHP" not in missing_bindings(concept, {**dict.fromkeys(BINDINGS, ""), "PHP": text}), text
            assert "PHP" in missing_bindings(concept, dict.fromkeys(BINDINGS, ""))

    def test_the_status_of_a_delete_body_agrees_with_the_code(self) -> None:
        """The row changes with the last of the server, Python and PHP."""
        rows = read_table(self.page, "### Methods with a body")
        assert delete_problems(rows, read_delete_sources(ROOT)) == []

    def test_a_wrong_status_of_a_delete_body_is_a_problem(self) -> None:
        """The check fails in both directions."""
        link = "planned ([#231](https://github.com/Goldziher/spikard/issues/231))"
        accepted = {
            "the server": "    if !expects_body && is_empty {",
            "Python": '_BODYLESS_METHODS = frozenset({"GET", "HEAD"})',
            "PHP": "function delete(string $path, callable $handler, ?string $body = null)",
        }
        row = {"Methods": "DELETE", "Declared body": "accepted"}
        planned, available = {**row, "Status": link}, {**row, "Status": AVAILABLE}
        assert delete_problems([available], accepted) == []
        assert delete_problems([planned], accepted) == ["DELETE: accepted everywhere, so mark it available"]
        for name in DELETE_BODY:
            assert delete_problems([planned], {**accepted, name: ""}) == []
            assert delete_problems([available], {**accepted, name: ""}) == [
                f"DELETE: marked available, but {name} does not accept a body"
            ]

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
