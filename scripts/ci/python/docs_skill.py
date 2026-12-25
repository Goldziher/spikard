"""Fill the programs of the public agent skill from the regions of examples/.

A marker in a reference of the skill names a region, and the fenced block below it is the code of that region:

    <!-- example: python/hello-world/app -->

`docs_build.py render` writes the blocks. `docs_build.py check` reports a block that differs from its region, a block in
one of LANGUAGES without a marker, and a language that does not show all of TOPICS. Coding agents copy these programs,
so the skill has only programs whose example has a test.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import TYPE_CHECKING

import docs_regions

if TYPE_CHECKING:
    from pathlib import Path

SKILL = "plugin/.ai-rulez/skills/spikard"
LANGUAGES = ("python", "typescript", "ruby", "rust")
TOPICS = ("hello-world", "validation", "auth", "error-handling", "testing")
MARKER_RE = re.compile(r"^<!-- example: (?P<name>\S+) -->$")
NEAR_MARKER_RE = re.compile(r"<!--\s*example\b", re.IGNORECASE)


@dataclass
class Filled:
    """The skill with every marked block filled: the text of each page, the regions in use, and what is wrong."""

    pages: dict[str, str] = field(default_factory=dict)
    regions: list[str] = field(default_factory=list)
    problems: list[str] = field(default_factory=list)


def fill_page(name: str, text: str, blocks: dict[str, str], result: Filled) -> str:
    """Return the text of one page with every marked block filled."""
    lines = text.splitlines()
    fences = {block.line: block for block in docs_regions.code_blocks(text)}
    output: list[str] = []
    marked: set[int] = set()
    index = 0
    while index < len(lines):
        line = lines[index]
        output.append(line)
        index += 1
        marker = MARKER_RE.match(line)
        if marker is None:
            if NEAR_MARKER_RE.search(line):
                result.problems.append(f"{name}:{index}: not a valid example marker: {line.strip()}")
            continue
        # The opening fence is the second line below the marker, counted from 1. ~keep
        fence = fences.get(index + 2)
        if fence is not None:
            marked.add(fence.line)
        if fence is None or lines[index].strip():
            result.problems.append(f"{name}:{index}: the marker needs an empty line and a code block below it")
        elif marker["name"] not in blocks:
            result.problems.append(f"{name}:{index}: examples/ has no region {marker['name']}")
        else:
            result.regions.append(marker["name"])
            output += ["", *blocks[marker["name"]].splitlines()]
            index = fence.end
    result.problems += [
        f"{name}:{line}: {block.language} block without an example marker"
        for line, block in fences.items()
        if block.language in LANGUAGES and line not in marked
    ]
    return "\n".join(output) + "\n"


def fill(root: Path, regions: list[docs_regions.Region]) -> Filled:
    """Fill every page of the skill."""
    blocks = {f"{region.directory}/{region.name}": region.markdown for region in regions}
    result = Filled()
    for path in sorted((root / SKILL).rglob("*.md")):
        name = path.relative_to(root).as_posix()
        result.pages[name] = fill_page(name, path.read_text(encoding="utf-8"), blocks, result)
    shown = {tuple(name.split("/")[:2]) for name in result.regions}
    result.problems += [
        f"{SKILL}: no example {language}/{topic}"
        for language in LANGUAGES
        for topic in TOPICS
        if (language, topic) not in shown
    ]
    return result


def check(root: Path, regions: list[docs_regions.Region]) -> list[str]:
    """Report each program of the skill that is not a region."""
    result = fill(root, regions)
    print(f"skill    {len(result.regions)} programs in {len(result.pages)} pages")
    return result.problems + [
        f"{name}: differs from examples/; run `mise run docs:render`, then `mise run plugin:generate`"
        for name, text in result.pages.items()
        if (root / name).read_text(encoding="utf-8") != text
    ]
