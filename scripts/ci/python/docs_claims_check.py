#!/usr/bin/env python3
"""Fail when a hand-written page claims something that nothing backs.

- docs/concepts/versioning.md: every repository path in inline code, and every link into the repository or
  the docs, exists.
- docs/features.md: every list item links to a test, an example, a guide or a reference entry that exists.
- docs/roadmap.md: every table row has a status and links an issue, and every shipped `spikard-*` crate exists.
- docs/comparison.md: every table cell about another framework links a source pinned to a commit, and the page
  has no performance number.
- README.md equals templates/readme/root.md with its badge partial inserted.
- README.md, docs/index.md, docs/comparison.md and docs/guides/deployment.md never call the project ready for
  production.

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
COMPARISON = "docs/comparison.md"
README = "README.md"
README_TEMPLATE = "templates/readme/root.md"
BADGES = "templates/readme/partials/badges.html.jinja"
BADGES_INCLUDE = "{% include 'partials/badges.html.jinja' %}"
MATURITY_PAGES = (README, "docs/index.md", COMPARISON, "docs/guides/deployment.md")
NO_STATEMENT = "—"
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

PINNED_RE = re.compile(r"https://github\.com/[^/\s]+/[^/\s]+/blob/[0-9a-f]{40}/")
PERFORMANCE_RE = re.compile(
    r"\b\d[\d.,]*\s?(?:[kKM]\s?)?(?:(?:req|requests|ops|rps|msgs?)\b(?:\s?(?:/|per)\s?s\w*)?|[mnµu]s\b|milliseconds?\b"
    r"|[kKMG]i?B\b|%|x\s+(?:faster|slower|less|more))|\b\d[\d.,]*\s+times\s+(?:faster|slower)"
)
READY_RE = re.compile(r"\b(?:production[- ]ready|ready for production|battle[- ]tested)\b", re.IGNORECASE)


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


def table_rows(text: str) -> list[str]:
    """Return the body rows of every table, without the header and separator lines."""
    lines = text.splitlines()
    separators = {index for index, line in enumerate(lines) if re.fullmatch(r"\|(\s*:?-+:?\s*\|)+\s*", line)}
    return [
        line
        for index, line in enumerate(lines)
        if line.startswith("|") and index not in separators and index + 1 not in separators
    ]


def row_cells(row: str) -> list[str]:
    """Split one table row into its trimmed cells."""
    return [cell.strip() for cell in row.strip().strip("|").split("|")]


def check_comparison(_root: Path, text: str) -> tuple[int, list[str]]:
    """Check that each statement about another framework has a pinned source, and find performance numbers."""
    statements, problems = 0, []
    for row in table_rows(text):
        topic, _spikard, *others = row_cells(row)
        for cell in others:
            if cell == NO_STATEMENT:
                continue
            statements += 1
            links = LINK_RE.findall(cell)
            if not links or not all(PINNED_RE.match(link) for link in links):
                problems.append(f"{COMPARISON}: no source pinned to a commit: {topic}: {cell}")
    prose = LINK_RE.sub("", text)
    problems += [f"{COMPARISON}: performance number: {hit.group()}" for hit in PERFORMANCE_RE.finditer(prose)]
    return statements, problems


def check_readme(root: Path) -> tuple[int, list[str]]:
    """Check that rendering the root README template gives the committed README."""
    template = (root / README_TEMPLATE).read_text(encoding="utf-8")
    badges = (root / BADGES).read_text(encoding="utf-8").rstrip("\n")
    readme = (root / README).read_text(encoding="utf-8")
    if BADGES_INCLUDE not in template:
        return 0, [f"{README_TEMPLATE}: does not include {BADGES}"]
    rendered = template.replace(BADGES_INCLUDE, badges).splitlines()
    actual = readme.splitlines()
    if rendered == actual:
        return len(actual), []
    pairs = enumerate(zip(rendered, actual, strict=False), start=1)
    line = next((number for number, (want, got) in pairs if want != got), min(len(rendered), len(actual)) + 1)
    return len(actual), [f"{README}: differs from {README_TEMPLATE} at line {line}"]


def check_maturity(root: Path) -> tuple[int, list[str]]:
    """Find a claim that the project is ready for production."""
    problems = []
    for page in MATURITY_PAGES:
        text = (root / page).read_text(encoding="utf-8")
        problems += [f"{page}: claims readiness for production: {hit.group()}" for hit in READY_RE.finditer(text)]
    return len(MATURITY_PAGES), problems


def check_roadmap(root: Path, text: str) -> tuple[int, list[str]]:
    """Check the status and issue link of every table row, and the crates that shipped rows name."""
    rows = table_rows(text)
    problems = []
    for row in rows:
        cells = row_cells(row)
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
        (COMPARISON, "sourced statements", check_comparison),
    )
    for page, noun, check in checks:
        text = FENCE_RE.sub("", (root / page).read_text(encoding="utf-8"))
        links, broken = check_links(root, page, text)
        count, found = check(root, text)
        print(f"checked  {page:<30} {count} {noun}, {links} links into the repository")
        empty = empty or not count or not links
        problems += broken + found
    readme_lines, found = check_readme(root)
    print(f"checked  {README:<30} {readme_lines} lines against {README_TEMPLATE}")
    problems += found
    maturity_pages, found = check_maturity(root)
    print(f"checked  {maturity_pages} pages for a claim of readiness for production")
    problems += found
    empty = empty or not readme_lines
    for problem in problems:
        print(problem)
    print(f"{len(problems)} problems")
    if problems:
        return 1
    if empty:
        print("error: a page had nothing to check", file=sys.stderr)
        return EXIT_NOTHING_CHECKED
    return 0


if __name__ == "__main__":
    sys.exit(main())
