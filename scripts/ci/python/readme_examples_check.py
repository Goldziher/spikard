#!/usr/bin/env python3
"""Check the first example and the quick examples in README.md.

`docs_build.py` renders README.md from templates/readme/root.md and compares the two. This check reads the
result. The first three code blocks of README.md and docs/index.md must be the document, the generator command
and the generated handler of examples/python/openapi, in this order. The command is the one in the README of
that example. `crates/spikard-cli/tests/openapi_examples.rs` runs it and compares its output with the files.

Below "Quick example", the Python and TypeScript examples must use only symbols the packages export (see `doc_symbols.py`).
With the packages built, `--import-python` also imports the Python example, and `--tsc PROJECT` type-checks
the TypeScript example inside a directory that has `@spikard/node` and `typescript` installed.

Usage:
    python3 scripts/ci/python/readme_examples_check.py [--root PATH] [--import-python] [--tsc PROJECT]

Exit status: 0 when nothing is reported, 1 when something is, 2 when an example or its source is missing.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import docs_regions
from doc_symbols import LANGUAGES, Block, code_blocks

REPO_ROOT = Path(__file__).resolve().parents[3]
README = "README.md"
# The pages whose first example goes from a document to a handler, and the directory it comes from. ~keep
FIRST_PAGES = (README, "docs/index.md")
FIRST_EXAMPLE = "examples/python/openapi"
COMMAND = "spikard generate openapi "
SECTION = "## Quick example\n"
EXPECTED = ("python", "typescript")
EXIT_MISSING = 2
INCLUDE_RE = re.compile(r'^[ \t]*--8<--[ \t]+"([^"]+)"[ \t]*$', re.MULTILINE)


def example_section(root: Path, name: str) -> str:
    """Return the example section of one file, or exit when it has none."""
    _, found, rest = (root / name).read_text(encoding="utf-8").partition(SECTION)
    if not found:
        print(f"error: {name} has no {SECTION.strip()!r} section", file=sys.stderr)
        sys.exit(EXIT_MISSING)
    return rest.split("\n## ")[0]


def region(root: Path, name: str, wanted: str) -> str:
    """Return the code of one marked region, or exit when the file does not have it."""
    path = root / FIRST_EXAMPLE / name
    text = path.read_text(encoding="utf-8") if path.is_file() else ""
    found, _ = docs_regions.parse_regions(name, FIRST_EXAMPLE, docs_regions.FENCES[path.suffix], text)
    for candidate in found:
        if candidate.name == wanted:
            return candidate.code
    print(f"error: {FIRST_EXAMPLE}/{name} has no region {wanted}", file=sys.stderr)
    sys.exit(EXIT_MISSING)


def first_example(root: Path) -> list[tuple[str, str]]:
    """Return the language and the code of each block that the first example has to show."""
    readme = root / FIRST_EXAMPLE / README
    lines = readme.read_text(encoding="utf-8").splitlines() if readme.is_file() else []
    commands = [line for line in lines if line.startswith(COMMAND)]
    if len(commands) != 1:
        print(f"error: {FIRST_EXAMPLE}/{README} has {len(commands)} generator commands, not 1", file=sys.stderr)
        sys.exit(EXIT_MISSING)
    return [
        ("yaml", region(root, "openapi.yaml", "spec")),
        ("bash", f"{commands[0]}\n"),
        ("python", region(root, "skeleton/handlers.py", "handlers")),
    ]


def shown_blocks(root: Path, page: str) -> list[docs_regions.CodeBlock]:
    """Return the code blocks of a page, with those of the snippets it includes."""

    def snippet(match: re.Match[str]) -> str:
        path = root / "docs" / match[1]
        return path.read_text(encoding="utf-8") if path.is_file() else ""

    text = (root / page).read_text(encoding="utf-8")
    return docs_regions.code_blocks(INCLUDE_RE.sub(snippet, text))


def check_first_example(root: Path) -> list[str]:
    """Compare the first blocks of each page with their sources."""
    expected = first_example(root)
    problems = []
    for page in FIRST_PAGES:
        blocks = shown_blocks(root, page)
        for position, (language, code) in enumerate(expected):
            shown = blocks[position] if position < len(blocks) else None
            if shown is None or (shown.language, shown.code.rstrip("\n")) != (language, code.rstrip("\n")):
                problems.append(f"{page}: code block {position + 1} is not the {language} block of {FIRST_EXAMPLE}")
    print(f"compared {len(expected)} blocks of the first example in {len(FIRST_PAGES)} pages")
    return problems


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
    problems = check_first_example(root)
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
