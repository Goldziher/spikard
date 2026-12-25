#!/usr/bin/env python3
"""Check the quick examples in README.md and its twin, templates/readme/root.md.

The two files are edited by hand in tandem, so their example sections must be identical. The Python
and TypeScript examples must use only symbols the packages export (see `doc_symbols.py`). With the
packages built, `--import-python` also imports the Python example, and `--tsc PROJECT` type-checks
the TypeScript example inside a directory that has `@spikard/node` and `typescript` installed.

Usage:
    python3 scripts/ci/python/readme_examples_check.py [--root PATH] [--import-python] [--tsc PROJECT]

Exit status: 0 when nothing is reported, 1 when something is, 2 when an example is missing.
"""

from __future__ import annotations

import argparse
import subprocess
import sys
import tempfile
from pathlib import Path

from doc_symbols import LANGUAGES, Block, code_blocks

REPO_ROOT = Path(__file__).resolve().parents[3]
README = "README.md"
TWIN = "templates/readme/root.md"
SECTION = "## Quick example\n"
EXPECTED = ("python", "typescript")
EXIT_MISSING = 2


def example_section(root: Path, name: str) -> str:
    """Return the example section of one file, or exit when it has none."""
    _, found, rest = (root / name).read_text(encoding="utf-8").partition(SECTION)
    if not found:
        print(f"error: {name} has no {SECTION.strip()!r} section", file=sys.stderr)
        sys.exit(EXIT_MISSING)
    return rest.split("\n## ")[0]


def run_check(label: str, command: list[str], cwd: Path) -> list[str]:
    """Run one command and return its output as a problem when it fails."""
    result = subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)
    return [f"{label}: {(result.stderr or result.stdout).strip()}"] if result.returncode else []


def import_python(block: Block) -> list[str]:
    """Import the example as a module, which registers its routes and does not start the server."""
    with tempfile.TemporaryDirectory() as directory:
        (Path(directory) / "readme_example.py").write_text(block.code, encoding="utf-8")
        return run_check("python import", [sys.executable, "-c", "import readme_example"], Path(directory))


def check_types(block: Block, project: Path) -> list[str]:
    """Type-check the example with the TypeScript compiler installed in `project`."""
    source = project / "readme_example.ts"
    source.write_text(block.code, encoding="utf-8")
    options = ["--noEmit", "--strict", "--skipLibCheck", "--target", "es2022", "--module", "nodenext"]
    try:
        return run_check("tsc", ["npx", "--no-install", "tsc", *options, source.name], project)
    finally:
        source.unlink()


def main() -> int:
    """Run the check and return the process exit status."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help="repository tree to check")
    parser.add_argument("--import-python", action="store_true", help="import the example with the installed package")
    parser.add_argument("--tsc", type=Path, metavar="PROJECT", help="type-check the example in this project")
    args = parser.parse_args()
    root = args.root.resolve()
    section = example_section(root, README)
    problems = []
    if section != example_section(root, TWIN):
        problems.append(f"the example sections of {README} and {TWIN} differ")
    blocks = {block.lang: block for block in code_blocks(section)}
    missing = [lang for lang in EXPECTED if lang not in blocks]
    if missing:
        print(f"error: {README} has no example for {', '.join(missing)}", file=sys.stderr)
        return EXIT_MISSING
    for lang in EXPECTED:
        read, scan = LANGUAGES[lang]
        exports = read(root)
        if not exports.count():
            print(f"error: read no exports for {lang}", file=sys.stderr)
            return EXIT_MISSING
        problems += [f"{README} {lang} example: {hit}" for hit in scan(blocks[lang].code, exports, strict=True)]
    if args.import_python:
        problems += import_python(blocks["python"])
    if args.tsc:
        problems += check_types(blocks["typescript"], args.tsc.resolve())
    for problem in problems:
        print(problem)
    print(f"checked {len(EXPECTED)} examples, {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
