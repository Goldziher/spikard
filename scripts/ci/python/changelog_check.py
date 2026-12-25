#!/usr/bin/env python3
"""Fail when a changelog entry is not where a reader who upgrades will look for it.

The check reads `[Unreleased]` and every release from 0.18.0 on; older sections keep the form they were published in.

- The headings are Breaking, Added, Changed, Fixed and Internal, in this order, each at most once.
- Every entry is below one of them.
- An entry that raises a minimum version, or is marked `**Breaking**`, is below Breaking.
- Every entry below Breaking links its section of a migration guide by the address on the docs site, because the text is
  also the body of a GitHub release. The page and the section exist.

Usage:
    python3 scripts/ci/python/changelog_check.py [--root PATH]

Exit status: 0 when nothing is reported, 1 when something is, 2 when there was nothing to check.
"""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

from docs_claims_check import anchors

REPO_ROOT = Path(__file__).resolve().parents[3]
CHANGELOG = "CHANGELOG.md"
GUIDES = "docs/migration"
GUIDE_URL = "https://goldziher.github.io/spikard/migration/"
UNRELEASED = "Unreleased"
BREAKING = "Breaking"
HEADINGS = (BREAKING, "Added", "Changed", "Fixed", "Internal")
FIRST_CHECKED = (0, 18, 0)
EXIT_NOTHING_CHECKED = 2

SECTION_RE = re.compile(r"## \[([^\]]+)\]")
VERSION_RE = re.compile(r"(\d+)\.(\d+)\.(\d+)")
FENCE_RE = re.compile(r"\s*(```|~~~)")
COMMENT_RE = re.compile(r"<!--.*?-->", re.DOTALL)
ITEM_RE = re.compile(r"[-*+] ")
MARKER_RE = re.compile(r"\*\*breaking\b", re.IGNORECASE)
GUIDE_RE = re.compile(re.escape(f"]({GUIDE_URL}") + r"([\w.-]+)/#([\w-]+)\)")

PLATFORM = (
    r"(?<![\w.])(?:Python|Node(?:\.js)?|TypeScript|Ruby|PHP|Elixir|Erlang|Erlang/OTP|OTP|Go|Java|JDK|JVM|Kotlin|Gradle"
    r"|Android|\.NET|C#|Dart|Flutter|Swift|Xcode|macOS|iOS|Zig|Rust|MSRV|glibc)(?!\w)"
)
# A manifest field that holds a minimum version says both the platform and that it is a minimum. ~keep
MANIFEST_FIELD = r"(?<![\w-])(?:requires-python|rust-version|engines|required_ruby_version|minSdk)(?![\w-])"
# Up to 40 characters of the same sentence, then a version. A number of three digits or more is a status or a year. ~keep
TO_VERSION = r"(?:(?![.;!?]\s).){0,40}?(?<![\w./#])v?\d{1,2}(?!\d)"
PLATFORM_RE = re.compile(f"(?:{PLATFORM}|{MANIFEST_FIELD}){TO_VERSION}", re.DOTALL)
RAISE_RE = re.compile(
    r"\b(?:minimum|floor|MSRV|deployment target|at least|or (?:later|newer|higher|above)|required?|requires|requiring"
    r"|needs?|unsupported|(?:rais|bump)\w*\b.{0,40}\bversions?|(?:drop|remov|end|stop)\w*\b.{0,40}\bsupport"
    r"|no longer\b.{0,40}\b(?:support|run|work|build)\w*)\b|>=|≥|\d\+(?!\w)"
    rf"|{MANIFEST_FIELD}|\bdrop\w*\s+{PLATFORM}",
    re.IGNORECASE | re.DOTALL,
)


@dataclass
class Entry:
    """One top-level list item, or the prose directly below a heading."""

    release: str
    heading: str
    text: str
    line: int
    item: bool


@dataclass
class Heading:
    """One third-level heading of a release."""

    release: str
    name: str
    line: int


def is_checked(release: str) -> bool:
    """Whether the format applies to this section."""
    version = VERSION_RE.match(release)
    return release == UNRELEASED or (version is not None and tuple(map(int, version.groups())) >= FIRST_CHECKED)


def parse(text: str) -> tuple[list[str], list[Heading], list[Entry]]:
    """Return the checked sections, their headings and their entries."""
    releases: list[str] = []
    headings: list[Heading] = []
    entries: list[Entry] = []
    release = heading = fence = ""
    # A comment is no entry, but it keeps its lines, so that the reported line numbers stay right. ~keep
    text = COMMENT_RE.sub(lambda comment: "\n" * comment.group().count("\n"), text)
    for number, line in enumerate(text.splitlines(), start=1):
        marker = FENCE_RE.match(line)
        if marker and fence in ("", marker[1]):
            fence = "" if fence else marker[1]
        elif not fence and line.startswith("## "):
            section = SECTION_RE.match(line)
            release = section[1] if section and is_checked(section[1]) else ""
            heading = ""
            if release:
                releases.append(release)
            continue
        elif not fence and release and line.startswith("### "):
            heading = line.removeprefix("### ").strip()
            headings.append(Heading(release, heading, number))
            continue
        if not release or not line.strip():
            continue
        last = entries[-1] if entries else None
        item = not fence and ITEM_RE.match(line) is not None
        if item or last is None or (last.release, last.heading) != (release, heading):
            entries.append(Entry(release, heading, line, number, item))
        else:
            last.text += f"\n{line}"
    return releases, headings, entries


def check_headings(headings: list[Heading]) -> list[str]:
    """Check the names and the order of the headings of each release."""
    problems = []
    previous: Heading | None = None
    for heading in headings:
        where = f"{CHANGELOG}:{heading.line}: [{heading.release}]"
        if heading.name not in HEADINGS:
            problems.append(f"{where} unknown heading: {heading.name} (use {', '.join(HEADINGS)})")
            continue
        if previous and previous.release == heading.release:
            before, after = HEADINGS.index(previous.name), HEADINGS.index(heading.name)
            if before == after:
                problems.append(f"{where} heading appears twice: {heading.name}")
            elif before > after:
                problems.append(f"{where} heading must come before {previous.name}: {heading.name}")
        previous = heading
    return problems


def check_guides(root: Path, text: str) -> list[str]:
    """Return why an entry does not lead to a section of a migration guide."""
    links = GUIDE_RE.findall(text)
    if not links:
        return [f"links no section of a migration guide: {GUIDE_URL}<page>/#<section>"]
    problems = []
    for page, anchor in links:
        path = root / GUIDES / f"{page}.md"
        if not path.is_file():
            problems.append(f"links a guide that does not exist: {GUIDES}/{page}.md")
        elif anchor not in anchors(path):
            problems.append(f"links a section that does not exist: {GUIDES}/{page}.md#{anchor}")
    return problems


def check_entry(root: Path, entry: Entry) -> list[str]:
    """Check one entry against the rules of the heading it is below."""
    if entry.heading == BREAKING:
        problems = check_guides(root, entry.text)
    else:
        problems = []
        if entry.item and not entry.heading:
            problems.append("entry is not below a heading")
        if MARKER_RE.search(entry.text):
            problems.append(f"entry marked as breaking is not below {BREAKING}")
        if PLATFORM_RE.search(entry.text) and RAISE_RE.search(entry.text):
            problems.append(f"minimum version is not below {BREAKING}")
    where = f"{CHANGELOG}:{entry.line}: [{entry.release}]"
    return [f"{where} {problem}: {entry.text.splitlines()[0]}" for problem in problems]


def main() -> int:
    """Run the check and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to check")
    root = parser.parse_args().root.resolve()
    releases, headings, entries = parse((root / CHANGELOG).read_text(encoding="utf-8"))
    problems = check_headings(headings)
    for entry in entries:
        problems += check_entry(root, entry)
    if UNRELEASED not in releases:
        problems.append(f"{CHANGELOG}: no section [{UNRELEASED}]")
    breaking = sum(entry.heading == BREAKING for entry in entries)
    print(f"checked  {len(releases)} sections, {len(headings)} headings, {len(entries)} entries, {breaking} breaking")
    for problem in problems:
        print(problem)
    print(f"{len(problems)} problems")
    if problems:
        return 1
    if not entries:
        print("error: no entry was checked", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    return 0


if __name__ == "__main__":
    sys.exit(main())
