"""Read marked regions from examples/ and find the fenced code blocks of a Markdown page.

A region is the code between `region: <name>` and `endregion`, each alone in a comment of the file's language:

    # region: hello_route
    ...
    # endregion

The region `hello_route` of a file in `examples/python/hello-world/` becomes
`docs/snippets/python/hello-world/hello_route.md`. Regions may nest. A name is unique within its example directory.
A PHP region without `<?php` gets one, so that the snippet runs when a reader saves it as a file.
"""

from __future__ import annotations

import hashlib
import os
import re
import textwrap
from dataclasses import dataclass
from pathlib import Path

EXAMPLES = "examples"
SNIPPETS = "docs/snippets"
# The complete first program of a language, below docs/snippets/<language>/. ~keep
QUICKSTART = "hello-world/app.md"
# The fence language of each file type that can hold a region. ~keep
FENCES = {
    ".c": "c",
    ".cs": "csharp",
    ".dart": "dart",
    ".ex": "elixir",
    ".exs": "elixir",
    ".go": "go",
    ".graphql": "graphql",
    ".h": "c",
    ".java": "java",
    ".js": "javascript",
    ".kt": "kotlin",
    ".kts": "kotlin",
    ".mjs": "javascript",
    ".php": "php",
    ".proto": "protobuf",
    ".py": "python",
    ".rb": "ruby",
    ".rs": "rust",
    ".sh": "bash",
    ".sql": "sql",
    ".swift": "swift",
    ".toml": "toml",
    ".ts": "typescript",
    ".tsx": "tsx",
    ".xml": "xml",
    ".yaml": "yaml",
    ".yml": "yaml",
    ".zig": "zig",
}
IGNORED_DIRECTORIES = frozenset(
    {".build", ".dart_tool", ".gradle", ".mypy_cache", ".pytest_cache", ".ruff_cache", ".venv", ".zig-cache"}
    | {"__pycache__", "_build", "build", "deps", "dist", "node_modules", "obj", "target", "vendor"}
)

COMMENT = r"^[ \t]*(?:#|//|--|<!--)[ \t]*"
# The formatter deletes comments that match no preserved pattern, so a marker may end with `~keep`. ~keep
END = r"[ \t]*(?:~keep)?[ \t]*(?:-->)?[ \t]*$"
OPEN_RE = re.compile(COMMENT + r"region:[ \t]*(?P<name>[a-z0-9]+(?:[_-][a-z0-9]+)*)" + END)
CLOSE_RE = re.compile(COMMENT + r"endregion" + END)
NEAR_MARKER_RE = re.compile(
    COMMENT + r"(?:end[ _-]?region\b|region[ \t]*:|region[ \t]+[\w-]+" + END + ")", re.IGNORECASE
)

FENCE_RE = re.compile(r"^(?P<indent>[ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)?)(?P<mark>`{3,}|~{3,})(?P<info>[^`\n]*)$")
FENCE_LANGUAGE_RE = re.compile(r"\s*\{?\s*\.?([\w+#-]+)")
TITLE_RE = re.compile(r"""title=["']([^"']+)["']""")


@dataclass(frozen=True)
class Region:
    """One marked part of an example file."""

    directory: str
    name: str
    source: str
    fence: str
    code: str

    @property
    def snippet(self) -> str:
        """The repository path of the snippet file the region is written to."""
        return f"{SNIPPETS}/{self.directory}/{self.name}.md"

    @property
    def markdown(self) -> str:
        """The content of that snippet file."""
        mark = "`" * max(3, 1 + max((len(run) for run in re.findall(r"`+", self.code)), default=0))
        return f"{mark}{self.fence}\n{self.code}{mark}\n"


@dataclass(frozen=True)
class CodeBlock:
    """One fenced block of a page, with the lines of its opening and closing fence."""

    language: str
    title: str
    code: str
    line: int
    end: int = 0

    @property
    def digest(self) -> str:
        """Identify the block by its language and its code."""
        return hashlib.sha256(f"{self.language}\n{self.code}".encode()).hexdigest()[:12]


def normalize(code: str) -> str:
    """Remove the common indentation and the blank lines around a block."""
    return textwrap.dedent(code).strip("\n") + "\n"


def example_files(root: Path) -> list[Path]:
    """Every file under examples/<language>/ that is not a build product or documentation."""
    found = []
    for directory, names, files in os.walk(root / EXAMPLES):
        names[:] = sorted(set(names) - IGNORED_DIRECTORIES)
        if Path(directory) != root / EXAMPLES:
            found += [Path(directory) / name for name in sorted(files) if not name.endswith(".md")]
    return found


def parse_regions(source: str, directory: str, fence: str | None, text: str) -> tuple[list[Region], list[str]]:
    """Read the regions of one file, and report each marker that is wrong."""
    regions, problems = [], []
    active: list[tuple[str, int, list[str]]] = []
    for number, line in enumerate(text.splitlines(), start=1):
        if opened := OPEN_RE.match(line):
            if fence is None:
                problems.append(f"{source}:{number}: no fence language is known for this file type")
            active.append((opened["name"], number, []))
        elif CLOSE_RE.match(line):
            if not active:
                problems.append(f"{source}:{number}: endregion closes no region")
                continue
            name, start, lines = active.pop()
            code = normalize("\n".join(lines))
            if not code.strip():
                problems.append(f"{source}:{start}: region {name} is empty")
            elif fence is not None:
                # PHP prints a file without an opening tag, and the tag stands above the marker. ~keep
                if fence == "php" and not code.startswith("<?php"):
                    code = f"<?php\n\n{code}"
                regions.append(Region(directory, name, source, fence, code))
        elif NEAR_MARKER_RE.match(line):
            problems.append(f"{source}:{number}: not a valid region marker: {line.strip()}")
        else:
            for _, _, lines in active:
                lines.append(line)
    problems += [f"{source}:{start}: region {name} is not closed" for name, start, _ in active]
    return regions, problems


def read_regions(root: Path) -> tuple[list[Region], int, list[str]]:
    """Read every region under examples/. Returns the regions, the number of files read, and the problems."""
    regions: dict[str, Region] = {}
    problems: list[str] = []
    read = 0
    for path in example_files(root):
        source = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        read += 1
        directory = "/".join(path.relative_to(root / EXAMPLES).parts[:-1][:2])
        found, wrong = parse_regions(source, directory, FENCES.get(path.suffix), text)
        problems += wrong
        for region in found:
            if region.snippet in regions:
                first = regions[region.snippet].source
                problems.append(f"{source}: region {region.name} is already defined in {first}")
            else:
                regions[region.snippet] = region
    return list(regions.values()), read, problems


def code_blocks(text: str) -> list[CodeBlock]:
    """Return every fenced block of a page, including one that is never closed."""
    blocks = []
    lines = text.splitlines()
    index = 0
    while index < len(lines):
        opened = FENCE_RE.match(lines[index])
        if not opened:
            index += 1
            continue
        start, quoted = index, ">" in opened["indent"]
        close = re.compile(rf"^[ \t>]*{re.escape(opened['mark'][0])}{{{len(opened['mark'])},}}[ \t]*$")
        index += 1
        body = []
        while index < len(lines) and not close.match(lines[index]):
            body.append(re.sub(r"^[ \t]*>[ ]?", "", lines[index]) if quoted else lines[index])
            index += 1
        index += 1
        language = FENCE_LANGUAGE_RE.match(opened["info"])
        title = TITLE_RE.search(opened["info"])
        blocks.append(
            CodeBlock(
                language[1].lower() if language else "",
                title[1] if title else "",
                normalize("\n".join(body)),
                start + 1,
                min(index, len(lines)),
            )
        )
    return blocks
