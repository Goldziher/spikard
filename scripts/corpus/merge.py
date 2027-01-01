#!/usr/bin/env python3
"""Merge testing_data/ into the one fixture tree, fixtures/.

Nothing is written without --apply. The script is deterministic, and it can run again after a merge
brought cases or references back: a tree without testing_data/ stays as it is.

What happens to a file of testing_data/:

* An HTTP case that fixtures/ already has (same name, method, path and expected status) is dropped if the
  fixture says all that the case says. Another notation is no difference, such as `form_data` and an
  encoded body. If the case states an assertion or a precondition that the fixture lacks or contradicts,
  it is also converted, and the reason names the fixture and the fields. Two cases never share a fixture.
* Any other case is converted to the format of fixtures/schema.json and written to
  fixtures/pending/_<category>.json with the reason why no suite runs it. alef and the mock server
  read every other .json file under fixtures/, and skip a name that starts with `_`.
* An OpenAPI, AsyncAPI, OpenRPC, Protobuf or SQL document and the benchmark workloads move to
  specs/. They are inputs and not cases, and alef would refuse to load them as fixtures.
* The per-category schemas, the scripts and the READMEs describe the old format and are deleted, and so is
  the script that compared the two trees. The README of the published benchmark results moves with them.

References in tracked files follow: `testing_data/auth/01_jwt_valid_token.json` becomes
`fixtures/auth.json#jwt_authentication_valid_token`, which `load_fixture` in the spikard-http tests
reads. References that need a person are listed.

The table on stdout has the number of cases per category before and after. The exit status is 1 if a
case is lost, two cases claim one fixture, a file cannot be classified or a mention of testing_data is left.
"""

from __future__ import annotations

import argparse
import base64
import json
import re
import shutil
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any
from urllib.parse import parse_qsl

REPO_ROOT = Path(__file__).resolve().parents[2]
OLD = "testing_data"
PARITY_CHECK = "scripts/ci/python/fixture_parity_check.py"

HTTP_DIRS = frozenset(
    {
        "auth",
        "background",
        "body_limits",
        "compression",
        "content_types",
        "cookies",
        "cors",
        "di",
        "edge_cases",
        "headers",
        "http_methods",
        "json_bodies",
        "lifecycle_hooks",
        "multipart",
        "path_params",
        "query_params",
        "rate_limit",
        "request_id",
        "request_timeout",
        "static_files",
        "status_codes",
        "streaming",
        "url_encoded",
        "validation_errors",
    }
)
SPEC_DIRS = ("asyncapi_schemas", "bench", "openapi_schemas", "openrpc_schemas", "schemas", "sql_handlers")
# The .proto documents sit inside a directory whose other files are cases. ~keep
PROTO_DIR = "protobuf/schemas"


@dataclass(frozen=True)
class Protocol:
    """A directory whose cases are not HTTP fixtures."""

    category: str
    payload: str
    pending: str


CHANNEL = "The case describes one message of an AsyncAPI channel, not an exchange that a suite could run."
PROTOCOLS = {
    "graphql": Protocol(
        "graphql", "graphql", "The case needs resolvers, which the e2e fixture format of alef cannot describe."
    ),
    "jsonrpc": Protocol(
        "jsonrpc", "jsonrpc", "The case describes a method and its schemas, and no server registers that method."
    ),
    "protobuf": Protocol(
        "grpc", "grpc", "The case needs Protobuf messages, which the e2e fixture format of alef cannot describe."
    ),
    "sse": Protocol("sse", "channel", CHANNEL),
    "websockets": Protocol("websocket", "channel", CHANNEL),
}

# Files that hold no case: documentation, schemas and tools of the old format, and upload contents that
# the multipart cases also have inline. ~keep
RETIRED = re.compile(r"(^|/)(README\.md|schema\.json)$|^00-FIXTURE-SCHEMA\.json$|^scripts/|^multipart/files/")
CASE_KEYS = frozenset(
    {
        "name",
        "description",
        "category",
        "source",
        "tags",
        "notes",
        "handler",
        "request",
        "expected_response",
        "background",
    }
)
# Fields of a dropped case that the report does not compare with the fixture that stays. ~keep
NOT_COMPARED = ("name", "description", "category", "source", "tags")

# History, the output of generators, and this script with its tests. ~keep
NOT_REWRITTEN = (
    "CHANGELOG.md",
    "docs/adr/",
    "docs/reference/",
    "e2e/",
    "fixtures/",
    PARITY_CHECK,
    "scripts/corpus/",
    "scripts/tests/test_merge_corpus.py",
    "scripts/tests/test_validate_corpus.py",
    "skills/",
    "specs/",
    "test_apps/",
    f"{OLD}/",
)
# `spikard testing asyncapi` writes to a directory with the same name in the user's project. ~keep
CLI_OUTPUT = (
    ("crates/spikard-cli/", f"{OLD}/websockets/"),
    ("crates/spikard-cli/", f"{OLD}/sse/"),
    ("crates/spikard-cli/src/codegen/asyncapi/generators/python.rs", f'parent.parent / \\"{OLD}\\"'),
    ("crates/spikard-cli/src/codegen/engine.rs", f'output.join("{OLD}")'),
    ("crates/spikard-cli/src/operations/generate.rs", f'ProjectPath::from("{OLD}")'),
    ("crates/spikard-cli/tests/cli_asyncapi_smoke.rs", f'dir.path().join("{OLD}")'),
    ("crates/spikard-cli/tests/cli_asyncapi_smoke.rs", f'dir.path().join("bundle/{OLD}")'),
    ("crates/spikard-cli/tests/snapshots/mcp_tools.json", f'"default": "{OLD}"'),
    ("docs/cli/usage.md", f"--output ./{OLD}"),
    ("docs/mcp.md", f'`"{OLD}"` | Directory to write the fixtures to'),
    ("plugin/.ai-rulez/", f"Writes to `{OLD}/`"),
    ("plugin/.ai-rulez/", f"generated_bundle/{OLD}/"),
    ("plugin/.ai-rulez/", f"`output`: optional, default `{OLD}`"),
)


class MergeError(Exception):
    """The tree has something the script does not know how to convert."""


@dataclass
class Merge:
    """The converted tree in memory, and what became of every old case."""

    fixtures: dict[str, list[dict[str, Any]]]
    pending: dict[str, list[dict[str, Any]]]
    before: Counter[tuple[str, str]] = field(default_factory=Counter)
    # Old file -> where each of its cases is now, as (category, id, whether fixtures/ had it).
    targets: dict[str, list[tuple[str, str, bool]]] = field(default_factory=dict)
    # Old file -> the fixture that covers it, as (category, id).
    twins: dict[str, tuple[str, str]] = field(default_factory=dict)
    # Old file -> what it says and its twin does not, and the same without a change of notation.
    raw_differences: dict[str, list[str]] = field(default_factory=dict)
    differences: dict[str, list[str]] = field(default_factory=dict)
    specs: list[str] = field(default_factory=list)
    retired: list[str] = field(default_factory=list)


def slugify(name: str) -> str:
    """Return a name in the form of a fixture id."""
    words = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name)
    return re.sub(r"[^a-z0-9]+", "_", words.lower()).strip("_")


def title_slug(name: str) -> str:
    """Return the id that fixtures/ uses for a case with this name. It keeps `minLength` as one word."""
    return re.sub(r"[^a-z0-9]+", "_", name.lower()).strip("_")


def read_json(path: Path) -> Any:
    """Read a JSON file."""
    return json.loads(path.read_text(encoding="utf-8"))


def write_json(path: Path, value: object) -> None:
    """Write JSON in the layout of the hand-written fixture files."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def load_tree(directory: Path) -> tuple[dict[str, list[dict[str, Any]]], dict[str, list[dict[str, Any]]]]:
    """Return the generated and the pending cases of fixtures/, by category."""
    fixtures = {path.stem: read_json(path) for path in sorted(directory.glob("*.json")) if path.name != "schema.json"}
    pending = {path.stem[1:]: read_json(path) for path in sorted((directory / "pending").glob("_*.json"))}
    return fixtures, pending


def _operation(http: dict[str, Any]) -> tuple[str, str, int]:
    request = http["request"]
    return request["method"], request["path"].partition("?")[0], http["expected_response"]["status_code"]


def differences(old: object, new: object, path: str = "") -> list[str]:
    """List every place where a dropped case says something else than the fixture that stays."""
    if isinstance(old, dict) and isinstance(new, dict):
        found = []
        for key in sorted(old.keys() | new.keys()):
            if key not in new:
                found.append(f"{path}/{key}: only in {OLD}/: {json.dumps(old[key], ensure_ascii=False)}")
            elif key in old:
                found += differences(old[key], new[key], f"{path}/{key}")
        return found
    return (
        []
        if old == new
        else [f"{path}: {json.dumps(old, ensure_ascii=False)} -> {json.dumps(new, ensure_ascii=False)}"]
    )


def _pairs(values: dict[str, Any]) -> list[tuple[str, str]]:
    """Return form fields as the sorted pairs of an encoded body."""
    return sorted(
        (name, str(item)) for name, value in values.items() for item in (value if isinstance(value, list) else [value])
    )


def _multipart(body: str, content_type: str) -> object:
    """Return the parts of an encoded multipart body, or the body if it has no known boundary."""
    boundary = re.search(r'boundary="?([^";]+)', content_type)
    if boundary is None:
        return body
    parts = []
    for encoded in f"\r\n{body}".split(f"\r\n--{boundary[1]}")[1:]:
        if encoded.startswith("--"):
            break
        head, _, content = encoded.removeprefix("\r\n").partition("\r\n\r\n")
        headers = {
            name.lower(): value.strip() for name, _, value in (line.partition(":") for line in head.split("\r\n"))
        }
        disposition = dict(re.findall(r'(\w+)="([^"]*)"', headers.pop("content-disposition", "")))
        parts.append(
            _part(content=content, **disposition, content_type=headers.pop("content-type", None), headers=headers)
        )
    return sorted(parts, key=lambda part: json.dumps(part, sort_keys=True))


def _part(**values: object) -> dict[str, object]:
    return {key: value for key, value in values.items() if value is not None and value != {}}


def _old_parts(request: dict[str, Any]) -> object:
    """Return the `files` and the fields of an old multipart case in the form that `_multipart` has."""
    fields = {**request.get("form_data", {}), **request.get("data", {})}
    parts = [_part(name=name, content=value) for name, value in _pairs(fields)]
    for file in request.get("files") or []:
        extra = {key: value for key, value in file.items() if key != "field_name"}
        if extra.get("content_encoding") == "text":
            del extra["content_encoding"]
        parts.append(_part(name=file["field_name"], **extra))
    return sorted(parts, key=lambda part: json.dumps(part, sort_keys=True))


def _canonical_request(request: dict[str, Any]) -> dict[str, Any]:
    """Return a request with one notation for the query, the content type and the body."""
    path, _, query = request["path"].partition("?")
    query = query or request.get("query_string", "")
    headers = {name.lower(): value for name, value in request.get("headers", {}).items()}
    content_type = headers.pop("content-type", None) or request.get("content_type") or ""
    media_type = content_type.partition(";")[0].strip().lower()
    known = {"path", "query_string", "query_params", "headers", "content_type", "body", "form_data", "files", "data"}
    result = {key: value for key, value in request.items() if key not in known}
    result |= {"path": path, "headers": headers}
    if request.get("query_params"):
        result["query_params"] = request["query_params"]
    # A case may leave the string out if it has the parameters. ~keep
    if query or not request.get("query_params"):
        result["query"] = sorted(parse_qsl(query, keep_blank_values=True))
    if media_type:
        result["content_type"] = media_type
    body = request.get("body")
    if "files" in request or "data" in request:
        result["body"] = _old_parts(request)
    elif "form_data" in request:
        result["body"] = _pairs(request["form_data"])
    elif isinstance(body, str) and media_type == "multipart/form-data":
        result["body"] = _multipart(body, content_type)
    elif isinstance(body, str) and media_type == "application/x-www-form-urlencoded":
        result["body"] = sorted(parse_qsl(body, keep_blank_values=True))
    elif "body" in request:
        result["body"] = body
    return result


def _legacy_cors(handler: dict[str, Any]) -> dict[str, Any]:
    """Move `handler.cors` to `handler.middleware.cors`, unless the case has another policy there."""
    if "cors" not in handler:
        return handler
    middleware = handler.get("middleware") or {}
    if middleware.get("cors", handler["cors"]) != handler["cors"]:
        return handler
    moved = {key: value for key, value in handler.items() if key != "cors"}
    return moved | {"middleware": {**middleware, "cors": handler["cors"]}}


def _multipart_limits(handler: dict[str, Any]) -> dict[str, Any]:
    """Move `handler.middleware.multipart` to `handler.multipart`. The harness has no middleware of that name."""
    middleware = dict(handler.get("middleware") or {})
    if "multipart" not in middleware:
        return handler
    moved = handler | {"multipart": middleware.pop("multipart"), "middleware": middleware}
    return moved if middleware else {key: value for key, value in moved.items() if key != "middleware"}


def _canonical_handler(handler: dict[str, Any], media_type: str | None) -> dict[str, Any]:
    result = dict(_multipart_limits(_legacy_cors(handler)))
    if result.get("content_type") == media_type:
        result.pop("content_type", None)
    limit = ((result.get("middleware") or {}).get("body_limit") or {}).get("max_bytes")
    if result.get("max_body_size") == limit:
        result.pop("max_body_size", None)
    if not result.get("parameters"):
        result.pop("parameters", None)
    return result


def _chunk(chunk: dict[str, str]) -> str:
    """Return the text of one chunk of an old stream."""
    # The old format has a line feed as a backslash and an `n`. ~keep
    if chunk["type"] != "bytes":
        return chunk["value"].replace("\\n", "\n")
    content = base64.b64decode(chunk["base64"])
    try:
        return content.decode("utf-8")
    except UnicodeDecodeError:
        return content.decode("latin-1")


def _stream(case: dict[str, Any]) -> dict[str, Any]:
    """Return the content of a stream. How it is cut into chunks is not visible to a client."""
    if case.get("behaviour", {}).get("kind") == "stream":
        behaviour = case["behaviour"]
        return {"stream": {"content_type": behaviour["content_type"], "content": "".join(behaviour["chunks"])}}
    if "streaming" not in case:
        return {}
    content = "".join(map(_chunk, case["streaming"]["chunks"]))
    return {"stream": {"content_type": case["streaming"]["content_type"], "content": content}}


def canonical(case: dict[str, Any]) -> dict[str, Any]:
    """Return what an HTTP case of either tree states, in one notation."""
    http = case.get("http", case)
    request = _canonical_request(http["request"])
    expected = dict(http["expected_response"])
    if "headers" in expected:
        expected["headers"] = {
            name.lower(): value.lower() if name.lower() == "vary" else value
            for name, value in expected["headers"].items()
        }
    result = {"request": request, "expected_response": expected, **_stream(case)}
    if http.get("handler"):
        result["handler"] = _canonical_handler(http["handler"], request.get("content_type"))
    known = CASE_KEYS - {"background"} | {"streaming", "http", "behaviour", "id", "docs", "features", "skip"}
    return result | {key: value for key, value in case.items() if key not in known}


def match_twins(
    cases: dict[str, dict[str, Any]], fixtures: dict[str, list[dict[str, Any]]]
) -> dict[str, dict[str, Any]]:
    """Return the fixture that already covers each old HTTP case. A fixture covers one case at most.

    The name alone is not enough: `url_encoded` and `json_bodies` have different cases with the same name.
    fixtures/ sometimes has a number after the id for that reason. The category of the case comes first,
    then an equal request body, then the fewest differences.
    """
    by_id: dict[str, list[dict[str, Any]]] = {}
    for entry in (entry for entries in fixtures.values() for entry in entries if "http" in entry):
        for identifier in {entry["id"], re.sub(r"_\d+$", "", entry["id"])}:
            by_id.setdefault(identifier, []).append(entry)
    candidates = []
    for source, case in cases.items():
        for entry in by_id.get(title_slug(case["name"]), []):
            if _operation(entry["http"]) != _operation(case):
                continue
            old, new = canonical(case), canonical(entry)
            rank = (
                entry["category"] != source.partition("/")[0],
                old["request"].get("body") != new["request"].get("body"),
                len(differences(old, new)),
            )
            candidates.append((rank, source, entry["id"], entry))
    twins: dict[str, dict[str, Any]] = {}
    claimed: set[str] = set()
    for _, source, identifier, entry in sorted(candidates, key=lambda candidate: candidate[:3]):
        if source not in twins and identifier not in claimed:
            twins[source] = entry
            claimed.add(identifier)
    return twins


def _behaviour(category: str, http: dict[str, Any]) -> dict[str, Any]:
    """Describe what the handler does. A rejection or a preflight answer comes from the framework."""
    expected = http["expected_response"]
    if category == "cors" or http["request"]["method"] == "OPTIONS" or expected["status_code"] == 422:
        return {"kind": "fixed", "status": 200, "body": {"handler": "reached"}}
    behaviour = {"kind": "fixed", "status": expected["status_code"]}
    return behaviour | {key: expected[key] for key in ("headers", "body") if key in expected}


def convert_http(
    category: str,
    name: str,
    case: dict[str, Any],
    twin: dict[str, Any] | None = None,
    differing: list[str] | None = None,
) -> dict[str, Any]:
    """Convert an HTTP case that fixtures/ does not have, or has without everything that the case states."""
    unknown = case.keys() - CASE_KEYS
    if unknown:
        message = f"{name} has {sorted(unknown)}, which fixtures/schema.json has no place for"
        raise MergeError(message)
    pending = f"The case comes from {OLD}/, which no generator read. No suite has run it yet."
    if name.endswith(".disabled"):
        pending += " It was disabled there."
    if category == "cors":
        pending += " It does not state the CORS policy that it needs."
    handler = dict(case.get("handler") or {})
    if not handler:
        request = case["request"]
        handler = {"route": request["path"].partition("?")[0], "method": request["method"]}
        pending += " Its handler block was derived from the request."
    handler = _multipart_limits(_legacy_cors(handler))
    if twin:
        fields = sorted({".".join(line.partition(":")[0].split("/")[1:3]) for line in differing or []})
        pending = (
            f"fixtures/{twin['category']}.json has the active version, `{twin['id']}`, which lacks or contradicts "
            f"what this case states in: {', '.join(fields)}."
        )
    http = {"handler": handler, "request": case["request"], "expected_response": case["expected_response"]}
    fixture = {
        "id": title_slug(case["name"]),
        "category": category,
        "description": case["description"],
        "pending": pending,
        "behaviour": twin["behaviour"] if twin else _behaviour(category, http),
        "http": http,
    }
    if twin and "features" in twin:
        fixture["features"] = twin["features"]
    return fixture | {key: case[key] for key in ("tags", "notes", "background") if key in case}


def convert_protocol(protocol: Protocol, relative: str, content: object) -> list[dict[str, Any]]:
    """Convert a file of a protocol directory, which has one case, a list of cases or cases by name."""
    base = slugify(relative.partition("/")[2].removesuffix(".json"))
    if isinstance(content, list):
        cases = [(f"{base}_{slugify(case['name'])}", case["name"], case) for case in content]
    elif isinstance(content, dict) and "name" not in content:
        cases = [(f"{base}_{slugify(name)}", name, case) for name, case in content.items()]
    else:
        cases = [(base, None, content)]
    fixtures = []
    for suffix, name, case in cases:
        if not isinstance(case, dict):
            message = f"{relative} has a case that is not an object"
            raise MergeError(message)
        payload = {key: value for key, value in case.items() if key not in {"description", "tags"}}
        fixture = {
            "id": f"{protocol.category}_{suffix}",
            "category": protocol.category,
            "description": case.get("description") or f"{base}: {name}".replace("_", " "),
            "pending": protocol.pending,
            protocol.payload: payload if name is None else {"name": name, **payload},
        }
        fixtures.append(fixture | ({"tags": case["tags"]} if "tags" in case else {}))
    return fixtures


def add_pending(merge: Merge, fixture: dict[str, Any], source: str) -> None:
    """Add a converted case, or replace the one that an earlier run wrote."""
    category, identifier = fixture["category"], fixture["id"]
    taken = {entry["id"] for entries in merge.fixtures.values() for entry in entries}
    if identifier in taken:
        identifier = fixture["id"] = f"{category}_{identifier}"
    placed = {identifier for targets in merge.targets.values() for _, identifier, _ in targets}
    if identifier in taken | placed:
        message = f"{source}: the id `{identifier}` is taken"
        raise MergeError(message)
    others = [entry for entry in merge.pending.get(category, []) if entry["id"] != identifier]
    merge.pending[category] = sorted([*others, fixture], key=lambda entry: entry["id"])
    merge.targets.setdefault(source, []).append((category, identifier, False))


def plan(root: Path) -> Merge:
    """Convert testing_data/ in memory."""
    merge = Merge(*load_tree(root / "fixtures"))
    for column, tree in (("fixtures", merge.fixtures), ("pending", merge.pending)):
        merge.before.update({(category, column): len(entries) for category, entries in tree.items()})
    old = root / OLD
    http_cases: dict[str, dict[str, Any]] = {}
    for path in sorted(old.rglob("*")):
        relative = path.relative_to(old).as_posix()
        directory = relative.partition("/")[0]
        if path.is_dir() or "__pycache__" in path.parts:
            continue
        if (directory in SPEC_DIRS and (path.name != "README.md" or directory == "bench")) or relative.startswith(
            f"{PROTO_DIR}/"
        ):
            merge.specs.append(relative)
        elif RETIRED.search(relative):
            merge.retired.append(relative)
        elif directory in HTTP_DIRS and re.search(r"\.json(\.disabled)?$", relative):
            http_cases[relative] = read_json(path)
            merge.before[directory, OLD] += 1
        elif directory in PROTOCOLS and relative.endswith(".json"):
            protocol = PROTOCOLS[directory]
            for fixture in convert_protocol(protocol, relative, read_json(path)):
                merge.before[protocol.category, OLD] += 1
                add_pending(merge, fixture, relative)
        else:
            message = f"{OLD}/{relative} is neither a case nor a spec document that this script knows"
            raise MergeError(message)
    # A disabled case never ran, so it stays visible as a pending one. ~keep
    enabled = {source: case for source, case in http_cases.items() if not source.endswith(".disabled")}
    twins = match_twins(enabled, merge.fixtures)
    for source, case in http_cases.items():
        place_http(merge, source, case, twins.get(source))
    return merge


def place_http(merge: Merge, source: str, case: dict[str, Any], twin: dict[str, Any] | None) -> None:
    """Drop a case that its twin covers completely, and convert any other."""
    category = source.partition("/")[0]
    if twin is None:
        add_pending(merge, convert_http(category, source, case), source)
        return
    merge.twins[source] = (twin["category"], twin["id"])
    kept = {**twin, **twin["http"]}
    merge.raw_differences[source] = [
        line
        for key in sorted(case.keys() - set(NOT_COMPARED))
        for line in differences({key: case[key]}, {key: kept[key]} if key in kept else {})
    ]
    merge.differences[source] = differing = differences(canonical(case), canonical(twin))
    if differing:
        add_pending(merge, convert_http(category, source, case, twin, differing), source)
    else:
        merge.targets[source] = [(twin["category"], twin["id"], True)]


def lost_cases(
    merge: Merge, fixtures: dict[str, list[dict[str, Any]]], pending: dict[str, list[dict[str, Any]]]
) -> list[str]:
    """Compare a tree with every case that existed before."""
    ids = {
        (category, entry["id"], column)
        for column, tree in ((True, fixtures), (False, pending))
        for category, entries in tree.items()
        for entry in entries
    }
    lost = [
        f"{OLD}/{source}: {category}/{identifier}"
        for source, targets in merge.targets.items()
        for category, identifier, twin in targets
        if (category, identifier, twin) not in ids
    ]
    lost += [
        f"{OLD}/{source}: its twin {category}/{identifier}"
        for source, (category, identifier) in merge.twins.items()
        if (category, identifier, True) not in ids and (category, identifier, True) not in merge.targets.get(source, [])
    ]
    owners: dict[tuple[str, str, bool], set[str]] = {}
    for source, targets in merge.targets.items():
        twins = [(*merge.twins[source], True)] if source in merge.twins else []
        for target in [*targets, *twins]:
            owners.setdefault(target, set()).add(source)
    lost += [
        f"{category}/{identifier} stands for more than one case: {', '.join(sorted(sources))}"
        for (category, identifier, _), sources in sorted(owners.items())
        if len(sources) > 1
    ]
    placed = sum(len(targets) for targets in merge.targets.values())
    expected = sum(count for (_, column), count in merge.before.items() if column == OLD)
    if placed != expected:
        lost.append(f"{OLD}/ has {expected} cases, but {placed} were placed")
    after = {"fixtures": fixtures, "pending": pending}
    lost += [
        f"fixtures/ {column} {category}: {count} cases before, {len(after[column].get(category, []))} after"
        for (category, column), count in sorted(merge.before.items())
        if column in after and len(after[column].get(category, [])) < count
    ]
    return lost


def counts_table(merge: Merge, fixtures: dict[str, list[Any]], pending: dict[str, list[Any]]) -> str:
    """Render the number of cases per category as Markdown."""
    twins = Counter(source.partition("/")[0] for source in merge.twins)
    kept = Counter(source.partition("/")[0] for source, lines in merge.differences.items() if lines)
    header = [
        "category",
        "before: fixtures/",
        "before: fixtures/pending/",
        f"before: {OLD}/",
        "in both trees",
        "of them kept in pending/",
        "after: fixtures/",
        "after: fixtures/pending/",
    ]
    categories = sorted({category for category, _ in merge.before} | fixtures.keys() | pending.keys())
    rows = [
        [
            merge.before[category, "fixtures"],
            merge.before[category, "pending"],
            merge.before[category, OLD],
            twins[category],
            kept[category],
            len(fixtures.get(category, [])),
            len(pending.get(category, [])),
        ]
        for category in categories
    ]
    total = [sum(column) for column in zip(*rows, strict=True)] or [0] * (len(header) - 1)
    lines = [" | ".join(header), " | ".join(["---", *["---:"] * (len(header) - 1)])]
    lines += [
        " | ".join([name, *map(str, row)]) for name, row in zip([*categories, "total"], [*rows, total], strict=True)
    ]
    return "\n".join(f"| {line} |" for line in lines)


def _location(targets: list[tuple[str, str, bool]]) -> str:
    category, identifier, twin = targets[0]
    file = f"fixtures/{category}.json" if twin else f"fixtures/pending/_{category}.json"
    return f"{file}#{identifier}" if len(targets) == 1 else file


def rewrite(text: str, merge: Merge) -> str:
    """Point the references of a file at the merged tree."""
    text = re.sub(rf"\b{OLD}/({'|'.join((*SPEC_DIRS, PROTO_DIR))})\b", r"specs/\1", text)
    # A helper that joins the directory of a document later. ~keep
    text = re.sub(rf"\.\./{OLD}(?=[\"'])", "../specs", text)
    return re.sub(
        rf"\b{OLD}/([\w./-]+\.json)\b",
        lambda match: _location(merge.targets[match[1]]) if match[1] in merge.targets else match[0],
        text,
    )


def leftovers(name: str, text: str) -> list[str]:
    """List the lines that still mention testing_data, as a path or as a part of one."""
    found = []
    for number, line in enumerate(text.splitlines(), start=1):
        rest = line
        for prefix, output in CLI_OUTPUT:
            if name.startswith(prefix):
                rest = rest.replace(output, "")
        # A function with that name is no path. ~keep
        if re.search(rf"\b{OLD}\b(?!\()", rest):
            found.append(f"{name}:{number}: {line.strip()[:160]}")
    return found


def is_rewritten(name: str) -> bool:
    """Tell whether references in a tracked file follow the merge."""
    if name.startswith("plugin/"):
        return name.startswith("plugin/.ai-rulez/")
    return not name.startswith(NOT_REWRITTEN)


def rewrite_references(root: Path, merge: Merge, *, apply: bool) -> tuple[list[str], list[str]]:
    """Rewrite the references in tracked files. Return the changed files and the remaining references."""
    listed = subprocess.run(  # noqa: S603
        ["git", "grep", "-lIz", "--untracked", "-F", OLD],  # noqa: S607
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if listed.returncode not in {0, 1}:
        message = f"git grep failed: {listed.stderr.strip()}"
        raise MergeError(message)
    changed, remaining = [], []
    for name in sorted(filter(None, listed.stdout.split("\0"))):
        if not is_rewritten(name):
            continue
        path = root / name
        # newline="" keeps the line endings of the file. ~keep
        with path.open(encoding="utf-8", newline="") as file:
            text = file.read()
        new = rewrite(text, merge)
        if new != text:
            changed.append(name)
            if apply:
                with path.open("w", encoding="utf-8", newline="") as file:
                    file.write(new)
        remaining += leftovers(name, new)
    return changed, remaining


def write_tree(root: Path, merge: Merge) -> None:
    """Write the merged tree, and delete testing_data/ and the script that compared the two trees."""
    old = root / OLD
    for relative in merge.specs:
        target = root / "specs" / relative
        if target.exists() and target.read_bytes() != (old / relative).read_bytes():
            message = f"specs/{relative} and {OLD}/{relative} differ"
            raise MergeError(message)
    for category in {category for targets in merge.targets.values() for category, _, twin in targets if not twin}:
        write_json(root / "fixtures" / "pending" / f"_{category}.json", merge.pending[category])
    for relative in merge.specs:
        target = root / "specs" / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        (old / relative).replace(target)
    if old.exists():
        shutil.rmtree(old)
    (root / PARITY_CHECK).unlink(missing_ok=True)


def write_report(path: Path, merge: Merge) -> None:
    """Write what became of every file, for the pull request."""
    cases = {
        source: {
            "now": [
                f"{'fixtures' if twin else 'fixtures/pending'}/{category}/{name}" for category, name, twin in targets
            ],
            "twin": "/".join(["fixtures", *merge.twins[source]]) if source in merge.twins else None,
            "differences": merge.differences.get(source, []),
            "differences_with_another_notation": merge.raw_differences.get(source, []),
        }
        for source, targets in sorted(merge.targets.items())
    }
    write_json(
        path,
        {"fields_not_compared": NOT_COMPARED, "cases": cases, "moved_to_specs": merge.specs, "deleted": merge.retired},
    )


def main(argv: list[str] | None = None) -> int:
    """Run the merge and print the counts."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--apply", action="store_true", help="write the merged tree")
    parser.add_argument("--report", type=Path, help="write what became of every old file to this JSON file")
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="the repository to convert")
    arguments = parser.parse_args(argv)
    root = arguments.root.resolve()

    try:
        merge = plan(root)
        if arguments.apply:
            write_tree(root, merge)
        changed, remaining = rewrite_references(root, merge, apply=arguments.apply)
    except MergeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    # Count what is on disk, not what the script meant to write. ~keep
    fixtures, pending = load_tree(root / "fixtures") if arguments.apply else (merge.fixtures, merge.pending)
    lost = lost_cases(merge, fixtures, pending)
    if arguments.report:
        write_report(arguments.report, merge)

    print(counts_table(merge, fixtures, pending))
    differing = sum(bool(lines) for lines in merge.differences.values())
    print(
        f"\n{len(merge.twins)} old cases were in both trees: {len(merge.twins) - differing} dropped, {differing} kept in "
        "fixtures/pending/ because the active fixture does not say the same"
    )
    print(f"--report lists every difference except in: {', '.join(NOT_COMPARED)}")
    print(f"{len(merge.specs)} spec documents move to specs/, {len(merge.retired)} files of the old format are deleted")
    print(f"{len(changed)} files with references {'rewritten' if arguments.apply else 'to rewrite'}")
    for title, lines in (("lost cases", lost), ("references to fix by hand", remaining)):
        if lines:
            print(f"\n{len(lines)} {title}:", file=sys.stderr)
            print("\n".join(f"  {line}" for line in lines), file=sys.stderr)
    if not arguments.apply:
        print("\nNothing was written. Pass --apply to convert the tree.")
    return 1 if lost or remaining else 0


if __name__ == "__main__":
    raise SystemExit(main())
