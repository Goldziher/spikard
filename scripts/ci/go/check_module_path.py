#!/usr/bin/env python3
"""Fail when a file names the repository root as the Go module instead of packages/go.

The Go module is github.com/Goldziher/spikard/packages/go. The repository root has no go.mod, so
`go get github.com/Goldziher/spikard` cannot resolve. Its tags are packages/go/vX.Y.Z for the same
reason: Go requires the module's subdirectory as the tag prefix.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

MODULE = "github.com/Goldziher/spikard/packages/go"
TAG = "packages/go/vX.Y.Z"
SCANNED = (
    "README.md",
    "AGENTS.md",
    "alef.toml",
    "docs",
    "templates/readme",
    "packages/go/README.md",
    ".ai-rulez/rules",
    ".github/workflows",
    "e2e/ergonomic/go",
)
# Generated, untracked files and the scanned source of each.
OPTIONAL = {"AGENTS.md": ".ai-rulez/rules"}
# ADRs quote the wrong path to record the decision against it.
EXCLUDED = ("docs/adr",)

# A repository URL follows `://` or `@`. The Go proxy and pkg.go.dev put a module path after a host,
# and the proxy writes an uppercase letter as `!` and its lowercase form.
GO_COORDINATE = re.compile(
    r"(?:(?<![\w./@:-])|(?<=pkg\.go\.dev/)|(?<=pkg\.go\.dev/badge/)|(?<=proxy\.golang\.org/))"
    r"github\.com/!?goldziher/spikard(?P<module>/packages/go(?![\w-]))?(?![\w-])",
    re.IGNORECASE,
)
WRONG_TAG = re.compile(r"(?:(?<![\w/.-])|(?<=tags/))go/v[X\d${<]")


def scanned_files(root: Path) -> list[Path]:
    """List the text files to scan; a missing required path is an error."""
    excluded = [root / path for path in EXCLUDED]
    files: list[Path] = []
    for entry in SCANNED:
        path = root / entry
        if path.is_file():
            files.append(path)
        elif path.is_dir():
            files.extend(file for file in sorted(path.rglob("*")) if file.is_file())
        elif entry in OPTIONAL:
            print(f"{entry}: not present, scanned its source {OPTIONAL[entry]}")
        else:
            message = f"{entry} does not exist; update SCANNED"
            raise FileNotFoundError(message)
    return [file for file in files if not any(file.is_relative_to(path) for path in excluded)]


def check(root: Path) -> tuple[int, int, list[str]]:
    """Return the files read, the correct coordinates found and one message per wrong one or tag."""
    files = scanned_files(root)
    correct = 0
    wrong: list[str] = []
    for file in files:
        text = file.read_bytes().decode("utf-8", errors="replace")
        for number, line in enumerate(text.splitlines(), start=1):
            for match in GO_COORDINATE.finditer(line):
                if match["module"]:
                    correct += 1
                else:
                    wrong.append(f"{file.relative_to(root)}:{number}: use {MODULE}: {line.strip()}")
            if WRONG_TAG.search(line):
                wrong.append(f"{file.relative_to(root)}:{number}: use {TAG}: {line.strip()}")
    return len(files), correct, wrong


def main() -> int:
    """Scan the repository, or the root given as the only argument."""
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[3]
    files, correct, wrong = check(root)
    print(f"Read {files} files: {correct} correct Go coordinates, {len(wrong)} wrong coordinates or tags.")
    for message in wrong:
        print(message)
    if not correct:
        print("Found no correct Go coordinate; the check examined nothing useful.")
    return 1 if wrong or not correct else 0


if __name__ == "__main__":
    sys.exit(main())
