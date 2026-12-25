"""Read the notes of one version from CHANGELOG.md, and refuse a version that has none.

usage: changelog.py [version] [--root repository-root]

Prints the section of the version, by default the version in Cargo.toml. It is the body of the GitHub release, so the
command shows a maintainer what will be published. Exits with 1 when the section is missing, duplicated or empty, or
when it lists a breaking change without a migration note.

A breaking change is a `**Breaking**` entry, or any entry under a heading that contains "Breaking". A migration note is
a heading that contains "Migration" with text below it, or a link to a page of docs/migration.
"""

from __future__ import annotations

import argparse
import re
import sys
import tomllib
from pathlib import Path

import platforms

CHANGELOG = "CHANGELOG.md"
MIGRATION_PAGES = "docs/migration"
VERSION_HEADING = re.compile(r"## \[(?P<version>[^\]]+)\] - \d{4}-\d{2}-\d{2}\s*")
FENCE = re.compile(r"\s*(```|~~~)")
COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
BREAKING_ENTRY = re.compile(r"\*\*breaking\b", re.IGNORECASE)
MIGRATION_LINK = re.compile(r"\]\([^)\s]*\bmigration/(?P<page>[\w.-]+?)(?:\.md)?/?(?:#[^)\s]*)?\)")


class ChangelogError(ValueError):
    """The version must not be released with these notes."""


def workspace_version(root: Path) -> str:
    """The version in Cargo.toml."""
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def headings(lines: list[str]) -> list[int]:
    """The indexes of the heading lines, without the `#` lines of code blocks."""
    found, fence = [], ""
    for index, line in enumerate(lines):
        marker = FENCE.match(line)
        if marker and fence in ("", marker[1]):
            fence = "" if fence else marker[1]
        elif not fence and re.match(r"#{1,6} ", line):
            found.append(index)
    return found


def section(text: str, version: str) -> str:
    """The text below the heading of the version, up to the next version."""
    lines = text.splitlines()
    tops = [index for index in headings(lines) if lines[index].startswith(("# ", "## "))]
    matching = [
        index
        for index in tops
        if (heading := VERSION_HEADING.fullmatch(lines[index])) and heading["version"] == version
    ]
    if len(matching) != 1:
        raise ChangelogError(f"{CHANGELOG} must have one heading `## [{version}] - YYYY-MM-DD`, found {len(matching)}")
    end = min((index for index in tops if index > matching[0]), default=len(lines))
    return "\n".join(lines[matching[0] + 1 : end]).strip()


def subsections(body: str) -> list[tuple[str, str]]:
    """Each heading with the text directly below it. Text before the first heading has an empty heading."""
    lines = COMMENT.sub("", body).splitlines()
    starts = headings(lines)
    parts = [("", "\n".join(lines[: starts[0] if starts else len(lines)]))]
    for start, end in zip(starts, [*starts, len(lines)][1:], strict=True):
        parts.append((lines[start].lstrip("# "), "\n".join(lines[start + 1 : end])))
    return [(heading.lower(), text) for heading, text in parts if text.strip()]


def release_notes(root: Path, version: str) -> str:
    """The section of the version, after the checks."""
    body = section((root / CHANGELOG).read_text(encoding="utf-8"), version)
    parts = subsections(body)
    if not parts:
        raise ChangelogError(f"the section of {version} in {CHANGELOG} is empty")
    pages = {link["page"] for link in MIGRATION_LINK.finditer(body)}
    dangling = sorted(page for page in pages if not (root / MIGRATION_PAGES / f"{page}.md").is_file())
    if dangling:
        raise ChangelogError(
            f"the section of {version} links missing pages of {MIGRATION_PAGES}: {', '.join(dangling)}"
        )
    breaking = any("breaking" in heading or BREAKING_ENTRY.search(text) for heading, text in parts)
    if breaking and not pages and not any("migration" in heading for heading, _ in parts):
        message = f"the section of {version} has breaking changes, but no `### Migration` text and no link to a guide"
        raise ChangelogError(message)
    return body


def main(argv: list[str]) -> int:
    """Print the notes or the reason why there are none."""
    parser = argparse.ArgumentParser(description="Print the release notes of a version.")
    parser.add_argument("version", nargs="?")
    parser.add_argument("--root", type=Path, default=platforms.ROOT)
    arguments = parser.parse_args(argv)
    try:
        notes = release_notes(arguments.root, arguments.version or workspace_version(arguments.root))
    except ChangelogError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(notes)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
