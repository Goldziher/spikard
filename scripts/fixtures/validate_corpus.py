#!/usr/bin/env python3
"""Validate every case under fixtures/ against fixtures/schema.json, and print how many there were.

`uv run --no-project --with jsonschema==4.26.0 python scripts/fixtures/validate_corpus.py`
"""

from __future__ import annotations

import json
import sys
from collections import Counter
from pathlib import Path

from jsonschema import Draft202012Validator

REPO_ROOT = Path(__file__).resolve().parents[2]


def check_tree(directory: Path) -> tuple[Counter[str], list[str]]:
    """Return the number of cases per file, and every problem in the tree."""
    schema = json.loads((directory / "schema.json").read_text(encoding="utf-8"))
    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema)
    counts: Counter[str] = Counter()
    problems: list[str] = []
    seen: dict[str, str] = {}
    for path in sorted(directory.rglob("*.json")):
        name = path.relative_to(directory).as_posix()
        if name == "schema.json":
            continue
        pending = path.parent == directory / "pending"
        if not pending and path.parent != directory:
            problems.append(f"{name}: a case file is fixtures/<category>.json or fixtures/pending/_<category>.json")
            continue
        # alef and the mock server read every other file, so a pending case would become a test. ~keep
        if path.name.startswith("_") != pending:
            problems.append(f"{name}: the name of a file starts with `_` if and only if it is in fixtures/pending/")
            continue
        try:
            cases = json.loads(path.read_text(encoding="utf-8"))
        except ValueError as error:
            problems.append(f"{name}: {error}")
            continue
        errors = [
            f"{name}{error.json_path.removeprefix('$')}: {error.message[:300]}"
            for error in validator.iter_errors(cases)
        ]
        counts[name] = len(cases) if isinstance(cases, list) else 0
        if errors:
            problems += errors
            continue
        if not cases:
            problems.append(f"{name}: the file has no cases")
        for case in cases:
            identifier = case["id"]
            if identifier in seen:
                problems.append(f"{name}: `{identifier}` is also in {seen[identifier]}")
            seen[identifier] = name
            if case["category"] != path.stem.removeprefix("_"):
                problems.append(f"{name}: `{identifier}` has category `{case['category']}`")
            if ("pending" in case) != pending:
                problems.append(f"{name}: `{identifier}` {'needs' if pending else 'must not have'} `pending`")
    if not counts:
        problems.append(f"{directory} has no case files")
    return counts, problems


def main(root: Path = REPO_ROOT) -> int:
    """Validate the tree and print the counts."""
    counts, problems = check_tree(root / "fixtures")
    if (root / "testing_data").exists():
        problems.append("testing_data/ is a second fixture tree; run scripts/fixtures/merge_corpus.py --apply")
    for name, count in counts.items():
        print(f"{count:5} {name}")
    print(f"validated {len(counts)} files with {counts.total()} cases, {len(problems)} problems")
    for problem in problems:
        print(problem, file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
