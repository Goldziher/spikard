#!/usr/bin/env python3
"""Merge testing_data/ into the one fixture tree, fixtures/.

Nothing is written without --apply. The script is deterministic, and it can run again after a merge
brought cases or references back: a tree without testing_data/ stays as it is.

What happens to a file of testing_data/:

* An HTTP case that fixtures/ already has (same name, method, path and expected status) is dropped.
* Any other case is converted to the format of fixtures/schema.json and written to
  fixtures/pending/_<category>.json with the reason why no suite runs it. alef and the mock server
  read every other .json file under fixtures/, and skip a name that starts with `_`.
* An OpenAPI, AsyncAPI, OpenRPC, Protobuf or SQL document and the benchmark workloads move to
  specs/. They are inputs and not cases, and alef would refuse to load them as fixtures.
* The per-category schemas, the scripts and the READMEs describe the old format and are deleted.

References in tracked files follow: `testing_data/auth/01_jwt_valid_token.json` becomes
`fixtures/auth.json#jwt_authentication_valid_token`, which `load_fixture` in the spikard-http tests
reads. References that need a person are listed.

The table on stdout has the number of cases per category before and after. The exit status is 1 if a
case is lost, a file cannot be classified or a reference is left.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[2]
OLD = "testing_data"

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
    {"name", "description", "category", "source", "tags", "notes", "handler", "request", "expected_response"}
)

# History, the output of generators, and this script with its tests. ~keep
NOT_REWRITTEN = (
    "CHANGELOG.md",
    "docs/adr/",
    "docs/reference/",
    "e2e/",
    "fixtures/",
    "scripts/fixtures/",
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
    ("plugin/.ai-rulez/", f"Writes to `{OLD}/`"),
    ("plugin/.ai-rulez/", f"generated_bundle/{OLD}/"),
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


def find_twin(case: dict[str, Any], fixtures: dict[str, list[dict[str, Any]]]) -> dict[str, Any] | None:
    """Return the fixture that already covers an old HTTP case.

    The name alone is not enough: `url_encoded` and `json_bodies` have different cases with the same name.
    fixtures/ sometimes has a number after the id for that reason.
    """
    same_name = re.compile(re.escape(title_slug(case["name"])) + r"(_\d+)?")
    for entries in fixtures.values():
        for entry in entries:
            if "http" in entry and same_name.fullmatch(entry["id"]) and _operation(entry["http"]) == _operation(case):
                return entry
    return None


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


def _behaviour(category: str, http: dict[str, Any]) -> dict[str, Any]:
    """Describe what the handler does. A rejection or a preflight answer comes from the framework."""
    expected = http["expected_response"]
    if category == "cors" or http["request"]["method"] == "OPTIONS" or expected["status_code"] == 422:
        return {"kind": "fixed", "status": 200, "body": {"handler": "reached"}}
    behaviour = {"kind": "fixed", "status": expected["status_code"]}
    return behaviour | {key: expected[key] for key in ("headers", "body") if key in expected}


def convert_http(category: str, name: str, case: dict[str, Any]) -> dict[str, Any]:
    """Convert an HTTP case that fixtures/ does not have."""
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
    if "cors" in handler:
        handler["middleware"] = {**handler.get("middleware", {}), "cors": handler.pop("cors")}
    http = {"handler": handler, "request": case["request"], "expected_response": case["expected_response"]}
    fixture = {
        "id": title_slug(case["name"]),
        "category": category,
        "description": case["description"],
        "pending": pending,
        "behaviour": _behaviour(category, http),
        "http": http,
    }
    return fixture | {key: case[key] for key in ("tags", "notes") if key in case}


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
    for path in sorted(old.rglob("*")):
        relative = path.relative_to(old).as_posix()
        directory = relative.partition("/")[0]
        if path.is_dir() or "__pycache__" in path.parts:
            continue
        if directory in SPEC_DIRS and path.name != "README.md":
            merge.specs.append(relative)
        elif RETIRED.search(relative):
            merge.retired.append(relative)
        elif directory in HTTP_DIRS and re.search(r"\.json(\.disabled)?$", relative):
            case = read_json(path)
            merge.before[directory, OLD] += 1
            twin = None if relative.endswith(".disabled") else find_twin(case, merge.fixtures)
            if twin is None:
                add_pending(merge, convert_http(directory, relative, case), relative)
            else:
                merge.targets[relative] = [(twin["category"], twin["id"], True)]
                kept = {**twin, **twin["http"]}
                merge.differences[relative] = [
                    line
                    for key in sorted(case.keys() - {"name", "description", "category", "source", "tags", "notes"})
                    for line in differences({key: case[key]}, {key: kept[key]} if key in kept else {})
                ]
        elif directory in PROTOCOLS and relative.endswith(".json"):
            protocol = PROTOCOLS[directory]
            for fixture in convert_protocol(protocol, relative, read_json(path)):
                merge.before[protocol.category, OLD] += 1
                add_pending(merge, fixture, relative)
        else:
            message = f"{OLD}/{relative} is neither a case nor a spec document that this script knows"
            raise MergeError(message)
    return merge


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
    twins = Counter(
        PROTOCOLS[directory].category if directory in PROTOCOLS else directory
        for source, targets in merge.targets.items()
        for directory in [source.partition("/")[0]]
        for _, _, twin in targets
        if twin
    )
    header = [
        "category",
        "before: fixtures/",
        "before: fixtures/pending/",
        f"before: {OLD}/",
        "in both trees",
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
    text = re.sub(rf"\b{OLD}/({'|'.join(SPEC_DIRS)})\b", r"specs/\1", text)
    # A helper that joins the directory of a document later. ~keep
    text = re.sub(rf"\.\./{OLD}(?=[\"'])", "../specs", text)
    return re.sub(
        rf"\b{OLD}/([\w./-]+\.json)\b",
        lambda match: _location(merge.targets[match[1]]) if match[1] in merge.targets else match[0],
        text,
    )


def leftovers(name: str, text: str) -> list[str]:
    """List the lines that still name a path in testing_data/."""
    found = []
    for number, line in enumerate(text.splitlines(), start=1):
        rest = line
        for prefix, output in CLI_OUTPUT:
            if name.startswith(prefix):
                rest = rest.replace(output, "")
        if f"{OLD}/" in rest.replace(f"`{OLD}`/", ""):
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
    """Write the merged tree and delete testing_data/."""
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


def write_report(path: Path, merge: Merge) -> None:
    """Write what became of every file, for the pull request."""
    cases = {
        source: {
            "now": [
                f"{'fixtures' if twin else 'fixtures/pending'}/{category}/{name}" for category, name, twin in targets
            ],
            "differs_from_the_fixture_kept": merge.differences.get(source, []),
        }
        for source, targets in sorted(merge.targets.items())
    }
    write_json(path, {"cases": cases, "moved_to_specs": merge.specs, "deleted": merge.retired})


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
        f"\n{len(merge.differences)} old cases were in both trees; {differing} of them say something fixtures/ does not (see --report)"
    )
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
