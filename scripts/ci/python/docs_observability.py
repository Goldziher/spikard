#!/usr/bin/env python3
"""Fail when the observability page and the telemetry names module of spikard-http disagree.

The module declares the spans, fields and metrics in the macros `spans!`, `fields!` and `metrics!`, and the fixed values
as `pub const NAME: &str`. Each must have a table row on the page, under `## Spans`, `## Fields` or `## Metrics`, with the
name in the first cell. A fixed value may be in any table. A metric row must also state the kind, the unit and the labels,
and each field of a span row must be a field of the module. A row of a name that the module does not have fails too.

Usage:
    python3 scripts/ci/python/docs_observability.py [--root PATH]

Exit status: 0 when nothing is reported, 1 when something is, 2 when the module or the page could not be read.
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
NAMES = "crates/spikard-http/src/telemetry/names.rs"
PAGE = "docs/concepts/observability.md"
EXIT_NOTHING_CHECKED = 2

BLOCK_RE = r"^{kind}! \{{\n(.*?)^\}}"
ENTRY_RE = re.compile(r'^\s*([A-Z0-9_]+)\s*=\s*"([^"]+)",', re.MULTILINE)
METRIC_RE = re.compile(r'([A-Z0-9_]+)\s*=\s*"([^"]+)",\s*"([^"]+)",\s*(\w+),\s*\[([^\]]*)\]')
CONSTANT_RE = re.compile(r'^pub const \w+: &str = "([^"]+)";', re.MULTILINE)
CONSTANT_DECLARATION_RE = re.compile(r"^pub const \w+\s*:\s*&(?:'static\s+)?str\b", re.MULTILINE)
# ~keep A string can hold `=` and a comment can hold an entry, and neither declares a name.
NOT_CODE_RE = re.compile(r'"(?:[^"\\]|\\.)*"|//[^\n]*')
# ~keep The page does not show these, so a table in them documents nothing.
HIDDEN_RE = re.compile(r"<!--.*?(?:-->|\Z)|^[ \t]*(`{3,}|~{3,}).*?(?:^[ \t]*\1[ \t]*$|\Z)", re.DOTALL | re.MULTILINE)
CODE_RE = re.compile(r"`([^`]+)`")
SECTIONS = {"spans": "Spans", "fields": "Fields", "metrics": "Metrics"}
VALUES_SECTION = "Fixed values"


@dataclass(frozen=True)
class Names:
    """What the module declares. A metric maps to its kind, its unit and its labels."""

    spans: set[str]
    fields: set[str]
    metrics: dict[str, tuple[str, str, frozenset[str]]]
    constants: set[str]


def read_names(source: str) -> Names:
    """Read the declarations of the module, and raise when a kind of them is missing or was not read completely."""
    blocks = {}
    for kind in SECTIONS:
        found = re.search(BLOCK_RE.format(kind=kind), source, re.DOTALL | re.MULTILINE)
        if not found:
            raise ValueError(f"no {kind}! block")
        blocks[kind] = found[1]
    # ~keep An entry that a pattern does not match would leave a name unchecked, so the counts must agree.
    declared = {
        kind: len(re.findall(r"\b[A-Z0-9_]+\s*=", NOT_CODE_RE.sub("", block))) for kind, block in blocks.items()
    }
    spans = ENTRY_RE.findall(blocks["spans"])
    fields = ENTRY_RE.findall(blocks["fields"])
    metrics = METRIC_RE.findall(blocks["metrics"])
    for kind, read in (("spans", spans), ("fields", fields), ("metrics", metrics)):
        if not declared[kind] or declared[kind] != len(read):
            raise ValueError(f"{kind}! declares {declared[kind]} names, and {len(read)} were read")
    constants = CONSTANT_RE.findall(source)
    declared_constants = len(CONSTANT_DECLARATION_RE.findall(source))
    if declared_constants != len(constants):
        raise ValueError(f"the module declares {declared_constants} string constants, and {len(constants)} were read")
    labels = dict(fields)
    return Names(
        spans={name for _, name in spans},
        fields={name for _, name in fields},
        metrics={
            name: (kind.lower(), unit, frozenset(labels[label.strip()] for label in used.split(",") if label.strip()))
            for _, name, unit, kind, used in metrics
        },
        constants=set(constants),
    )


def table_rows(page: str) -> dict[str, list[list[str]]]:
    """The body rows of the tables whose first cell is code, by `## ` section."""
    rows: dict[str, list[list[str]]] = {}
    section = ""
    for line in HIDDEN_RE.sub("", page).splitlines():
        if line.startswith("## "):
            section = line[3:].strip()
        elif line.startswith("|"):
            cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
            if CODE_RE.fullmatch(cells[0]):
                rows.setdefault(section, []).append(cells)
    return rows


def check(names: Names, page: str) -> list[str]:
    """Every difference between the module and the page."""
    rows = table_rows(page)
    problems = []
    listed: dict[str, dict[str, list[str]]] = {}
    for kind, section in SECTIONS.items():
        listed[kind] = {}
        for row in rows.get(section, []):
            name = row[0].strip("`")
            if name in listed[kind]:
                problems.append(f"the {section} table has `{name}` twice")
            listed[kind][name] = row
        declared = set(getattr(names, kind))
        problems += [f"the {section} table lacks `{name}`" for name in sorted(declared - set(listed[kind]))]
        problems += [
            f"the {section} table has `{name}`, which the module does not declare"
            for name in sorted(set(listed[kind]) - declared - names.constants)
        ]

    problems += [
        f"the {VALUES_SECTION} table has `{value}`, which the module does not declare"
        for value in sorted({row[0].strip("`") for row in rows.get(VALUES_SECTION, [])} - names.constants)
    ]

    in_tables = {row[0].strip("`") for section in rows.values() for row in section}
    problems += [f"no table has the value `{value}`" for value in sorted(names.constants - in_tables)]

    spans = {name: row for name, row in listed["spans"].items() if name in names.spans}
    for name, row in sorted(spans.items()):
        problems += [
            f"span `{name}` lists `{field}`, which is no field"
            for field in CODE_RE.findall(row[-1])
            if field not in names.fields
        ]
    shown = {field for row in listed["spans"].values() for field in CODE_RE.findall(row[-1])}
    labels = {label for _, _, used in names.metrics.values() for label in used}
    problems += [f"no span or metric has the field `{field}`" for field in sorted(names.fields - shown - labels)]

    for name, (kind, unit, used) in sorted(names.metrics.items()):
        row = listed["metrics"].get(name)
        if row is None:
            continue
        if len(row) < 4 or (row[1], row[2], frozenset(CODE_RE.findall(row[3]))) != (kind, f"`{unit}`", used):
            expected = ", ".join(f"`{label}`" for label in sorted(used))
            problems.append(f"metric `{name}` needs the kind {kind}, the unit `{unit}` and the labels {expected}")
    return problems


def main(argv: list[str] | None = None) -> int:
    """Run the check and report what differs."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=REPO_ROOT)
    root = parser.parse_args(argv).root
    try:
        names = read_names((root / NAMES).read_text(encoding="utf-8"))
        page = (root / PAGE).read_text(encoding="utf-8")
    except (OSError, ValueError, KeyError) as error:
        print(f"error: {error}", file=sys.stderr)
        return EXIT_NOTHING_CHECKED

    problems = check(names, page)
    for problem in problems:
        print(f"{PAGE}: {problem}")
    print(
        f"checked {len(names.spans)} spans, {len(names.fields)} fields, {len(names.metrics)} metrics "
        f"and {len(names.constants)} values: {len(problems)} problems"
    )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
