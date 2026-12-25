#!/usr/bin/env python3
"""Fail when the versioning, features or roadmap page claims something the repository cannot back.

- docs/concepts/versioning.md: every repository path in inline code, and every link into the repository or
  the docs, exists.
- docs/features.md: every list item links to a test, an example, a guide or a reference entry that exists.
- docs/roadmap.md: every table row has a status and links an issue, and every shipped `spikard-*` crate exists.

Usage:
    python3 scripts/ci/python/docs_claims_check.py [--root PATH]

Exit status: 0 when nothing is reported, 1 when something is, 2 when a page had nothing to check.
"""

from __future__ import annotations

import argparse
import re
import sys
import unicodedata
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
VERSIONING = "docs/concepts/versioning.md"
FEATURES = "docs/features.md"
ROADMAP = "docs/roadmap.md"
REPO_URL = "https://github.com/Goldziher/spikard/"
STATUSES = ("Shipped", "In progress", "Planned")
EXIT_NOTHING_CHECKED = 2

FENCE_RE = re.compile(r"^(```|~~~).*?^\1\s*$", re.MULTILINE | re.DOTALL)
CODE_RE = re.compile(r"`([^`\n]+)`")
LINK_RE = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
HEADING_RE = re.compile(r"^#+\s+(.+?)\s*$", re.MULTILINE)
ITEM_RE = re.compile(r"^\s*(?:[-*+]|\d+\.)\s+(.*(?:\n[ \t]+(?![-*+] ).*)*)", re.MULTILINE)
CRATE_RE = re.compile(r"\bspikard-[a-z0-9-]*[a-z0-9]\b")
EVIDENCE = re.compile(
    r"^(crates/[^/]+/(tests|examples|include)/|e2e/|examples/|docs/(reference|guides|cli|getting-started)/|docs/mcp\.md$)"
)


def anchors(page: Path) -> set[str]:
    """Return the heading anchors of a Markdown page."""
    found = set()
    for heading in HEADING_RE.findall(FENCE_RE.sub("", page.read_text(encoding="utf-8"))):
        plain = LINK_RE.sub("", heading).replace("`", "")
        ascii_only = unicodedata.normalize("NFKD", plain).encode("ascii", "ignore").decode()
        found.add(re.sub(r"[\s-]+", "-", re.sub(r"[^\w\s-]", "", ascii_only).strip().lower()))
    return found


def resolve(root: Path, page: str, link: str) -> tuple[str | None, str | None]:
    """Return the repository path a link points to, and a problem when that target is missing."""
    target, _, fragment = link.partition("#")
    blob = re.match(re.escape(REPO_URL) + r"(?:blob|tree)/main/(.+)", target)
    if blob:
        path = root / blob.group(1)
    elif "://" in target or target.startswith("mailto:"):
        return None, None
    else:
        path = (root / page).parent / target if target else root / page
    path = path.resolve()
    if not path.is_relative_to(root) or not path.exists():
        return None, f"link target does not exist: {link}"
    if fragment and path.suffix == ".md" and fragment not in anchors(path):
        return None, f"link anchor does not exist: {link}"
    return str(path.relative_to(root)), None


def cited_paths(root: Path, text: str) -> list[str]:
    """Return the inline-code spans that name a path under a top-level entry of the repository."""
    spans = [span.strip() for span in CODE_RE.findall(text)]
    return [span for span in spans if re.fullmatch(r"[\w.-]+/[\w./-]+", span) and (root / span.split("/")[0]).is_dir()]


def check_links(root: Path, page: str, text: str) -> tuple[int, list[str]]:
    """Check every link of a page that points into the repository."""
    checked, problems = 0, []
    for link in LINK_RE.findall(text):
        path, problem = resolve(root, page, link)
        checked += path is not None or problem is not None
        if problem:
            problems.append(f"{page}: {problem}")
    return checked, problems


def check_versioning(root: Path, text: str) -> tuple[int, list[str]]:
    """Check that every repository path the page cites exists."""
    paths = cited_paths(root, text)
    return len(paths), [
        f"{VERSIONING}: cited path does not exist: {path}" for path in paths if not (root / path).exists()
    ]


def check_features(root: Path, text: str) -> tuple[int, list[str]]:
    """Check that every feature links to evidence."""
    items = ITEM_RE.findall(text)
    problems = []
    for item in items:
        targets = [resolve(root, FEATURES, link)[0] for link in LINK_RE.findall(item)]
        if not any(target and EVIDENCE.match(target) for target in targets):
            problems.append(f"{FEATURES}: no test, example, guide or reference link: {item.splitlines()[0]}")
    return len(items), problems


def check_roadmap(root: Path, text: str) -> tuple[int, list[str]]:
    """Check the status and issue link of every table row, and the crates that shipped rows name."""
    lines = text.splitlines()
    separators = {index for index, line in enumerate(lines) if re.fullmatch(r"\|(\s*:?-+:?\s*\|)+\s*", line)}
    rows = [
        line
        for index, line in enumerate(lines)
        if line.startswith("|") and index not in separators and index + 1 not in separators
    ]
    problems = []
    for row in rows:
        cells = [cell.strip() for cell in row.strip().strip("|").split("|")]
        status = next((cell for cell in cells if cell in STATUSES), None)
        if status is None:
            problems.append(f"{ROADMAP}: no status: {cells[0]}")
        if not re.search(re.escape(REPO_URL) + r"issues/\d+", row):
            problems.append(f"{ROADMAP}: no issue link: {cells[0]}")
        if status == "Shipped":
            problems += [
                f"{ROADMAP}: shipped crate does not exist: {crate}"
                for crate in CRATE_RE.findall(row)
                if not (root / "crates" / crate).is_dir()
            ]
    return len(rows), problems


def main() -> int:
    """Run the check and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to check")
    root = parser.parse_args().root.resolve()
    problems: list[str] = []
    empty = False
    checks = (
        (VERSIONING, "cited paths", check_versioning),
        (FEATURES, "features", check_features),
        (ROADMAP, "roadmap rows", check_roadmap),
    )
    for page, noun, check in checks:
        text = FENCE_RE.sub("", (root / page).read_text(encoding="utf-8"))
        links, broken = check_links(root, page, text)
        count, found = check(root, text)
        print(f"checked  {page:<30} {count} {noun}, {links} links into the repository")
        empty = empty or not count or not links
        problems += broken + found
    for problem in problems:
        print(problem)
    print(f"{len(problems)} problems in {len(checks)} pages")
    if problems:
        return 1
    if empty:
        print("error: a page had nothing to check", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    return 0


if __name__ == "__main__":
    sys.exit(main())
