"""Fill the programs of the public skill from the regions of ``examples/``.

A marker in a reference of the skill names a region, and the fenced block below it is the code of that region:

    <!-- example: python/hello-world/app -->

The regions are the ones that the documentation uses (``scripts/ci/python/docs_regions.py``), so the programs an agent
reads are the programs that CI runs. A block for one of the languages of ``LANGUAGES`` without a marker is an error,
and so is a language that does not have all of ``TOPICS``.

Usage:
    python3 scripts/sync_skill_examples.py          # write the blocks
    python3 scripts/sync_skill_examples.py --check  # fail when a block differs from its region
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts" / "ci" / "python"))

import docs_regions  # noqa: E402

SKILL = "plugin/.ai-rulez/skills/spikard"
LANGUAGES = ("python", "typescript", "ruby", "rust")
TOPICS = ("hello-world", "validation", "auth", "error-handling", "testing")
MARKER_RE = re.compile(r"^<!-- example: (?P<name>\S+) -->$")
NEAR_MARKER_RE = re.compile(r"<!--\s*example\b", re.IGNORECASE)


def fill(text: str, page: str, blocks: dict[str, str]) -> tuple[str, list[str], list[str]]:
    """Return ``text`` with every marked block filled, the regions it names, and the problems."""
    lines = text.splitlines()
    fences = {block.line: block for block in docs_regions.code_blocks(text)}
    output: list[str] = []
    used: list[str] = []
    problems: list[str] = []
    marked: set[int] = set()
    index = 0
    while index < len(lines):
        line = lines[index]
        output.append(line)
        index += 1
        marker = MARKER_RE.match(line)
        if marker is None:
            if NEAR_MARKER_RE.search(line):
                problems.append(f"{page}:{index}: not a valid example marker: {line.strip()}")
            continue
        # The opening fence is the second line below the marker, counted from 1. ~keep
        fence = fences.get(index + 2)
        if fence is not None:
            marked.add(fence.line)
        if fence is None or lines[index].strip():
            problems.append(f"{page}:{index}: the marker needs an empty line and a code block below it")
        elif marker["name"] not in blocks:
            problems.append(f"{page}:{index}: examples/ has no region {marker['name']}")
        else:
            used.append(marker["name"])
            output += ["", *blocks[marker["name"]].splitlines()]
            index = fence.end
    problems += [
        f"{page}:{line}: a {block.language} block without an example marker"
        for line, block in fences.items()
        if block.language in LANGUAGES and line not in marked
    ]
    return "\n".join(output) + "\n", used, problems


def missing_topics(used: list[str]) -> list[str]:
    """Name every topic that the skill does not show for a language."""
    shown = {tuple(name.split("/")[:2]) for name in used}
    return [
        f"{SKILL}: no example {language}/{topic}"
        for language in LANGUAGES
        for topic in TOPICS
        if (language, topic) not in shown
    ]


def main(argv: list[str] | None = None) -> int:
    """Write or check the blocks and return the exit code."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--check", action="store_true", help="write nothing and fail on a difference")
    parser.add_argument("--root", type=Path, default=ROOT, help="repository root")
    args = parser.parse_args(argv)

    regions, _, problems = docs_regions.read_regions(args.root)
    blocks = {f"{region.directory}/{region.name}": region.markdown for region in regions}
    used: list[str] = []
    changed: dict[Path, str] = {}
    for path in sorted((args.root / SKILL).rglob("*.md")):
        page = path.relative_to(args.root).as_posix()
        text = path.read_text(encoding="utf-8")
        filled, names, wrong = fill(text, page, blocks)
        used += names
        problems += wrong
        if filled != text:
            changed[path] = filled
    problems += missing_topics(used)

    # ~keep A page with a problem keeps its text, so that a missing region never empties a block.
    if args.check and not problems:
        problems = [f"{path.relative_to(args.root)} differs from examples/" for path in changed]
    if problems:
        print("\n".join(problems), file=sys.stderr)
        print("after a change in examples/, run `mise run plugin:generate`", file=sys.stderr)
        return 1
    if not args.check:
        for path, text in changed.items():
            path.write_text(text, encoding="utf-8")
    print(f"{len(used)} blocks of {SKILL} match examples/")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
