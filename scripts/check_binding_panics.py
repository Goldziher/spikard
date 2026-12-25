#!/usr/bin/env python3
"""Fail when the Rust of a generated binding can panic.

A panic in a binding aborts the host process or reaches it without a type, so the crates return an error
instead. This finds `.unwrap()`, `.expect(` and the panic macros outside comments, strings and
`#[cfg(test)]` items. The fix belongs in alef.toml or crates/spikard-alef-ext/src/emit/panics.rs, because
the files are generated.

usage: check_binding_panics.py [DIRECTORY ...]

Without arguments it scans the Python, Node, PHP, WebAssembly, Ruby and Elixir crates. It prints how many
files it scanned and fails when a directory has none.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCES = (
    "crates/spikard-py/src",
    "crates/spikard-node/src",
    "crates/spikard-php/src",
    "crates/spikard-wasm/src",
    "packages/ruby/ext",
    "packages/elixir/native",
)
BUILD_DIRECTORY = "target"

NOT_CODE = re.compile(
    r"""
    //[^\n]*
  | /\*.*?\*/
  | \bb?r(?P<hashes>\#*)".*?"(?P=hashes)
  | b?"(?:\\.|[^"\\])*"
  | b?'(?:\\[^'\n]+|[^\\'\n])'
    """,
    re.DOTALL | re.VERBOSE,
)
TEST_ITEM = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
PANIC = re.compile(
    r"\.\s*(?:unwrap|unwrap_err)\s*\(\s*\)|\.\s*(?:expect|expect_err)\s*\("
    r"|\b(?:panic|unreachable|todo|unimplemented)\s*!"
)


class CheckError(Exception):
    """The check has nothing to examine."""


def blank(text: str) -> str:
    """Replace a text by spaces and keep its line breaks, so that later positions do not move."""
    return re.sub(r"[^\n]", " ", text)


def item_end(code: str, start: int) -> int:
    """Return where the item that starts at a position ends: after its block, or after its semicolon."""
    depth = 0
    for match in re.finditer(r"[{};]", code[start:]):
        depth += {"{": 1, "}": -1, ";": 0}[match.group()]
        if depth <= 0:
            return start + match.end()
    return len(code)


def production_code(source: str) -> str:
    """Return a Rust source with its comments, literals and test items blanked."""
    code = NOT_CODE.sub(lambda match: blank(match.group()), source)
    while match := TEST_ITEM.search(code):
        end = item_end(code, match.end())
        code = code[: match.start()] + blank(code[match.start() : end]) + code[end:]
    return code


def panics(source: str) -> list[int]:
    """Return the line of every call in a source that can panic."""
    code = production_code(source)
    return [code.count("\n", 0, match.end()) + 1 for match in PANIC.finditer(code)]


def is_compiled(path: Path) -> bool:
    """Whether the `lib.rs` beside a file declares it as a module.

    alef writes a `service.rs` that the crate does not compile when spikard-alef-ext renders its own copy.
    """
    library = path.with_name("lib.rs")
    if path == library or not library.is_file():
        return True
    declarations = re.findall(
        r'^\s*(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;',
        library.read_text(encoding="utf-8"),
        flags=re.MULTILINE,
    )
    return path.name in {file or f"{module}.rs" for file, module in declarations}


def scan(directory: Path) -> tuple[int, list[str]]:
    """Return how many files of a directory were scanned, and the findings."""
    files = [
        path for path in sorted(directory.rglob("*.rs")) if BUILD_DIRECTORY not in path.relative_to(directory).parts
    ]
    scanned = []
    findings = []
    for path in files:
        if not is_compiled(path):
            print(f"not compiled, skipped: {path}")
            continue
        scanned.append(path)
        source = path.read_text(encoding="utf-8")
        lines = source.splitlines()
        findings += [f"{path}:{number}: {lines[number - 1].strip()}" for number in panics(source)]
    if not scanned:
        message = f"{directory}: no Rust file to scan"
        raise CheckError(message)
    return len(scanned), findings


def main(arguments: list[str]) -> int:
    """Scan the directories and report every call that can panic."""
    directories = [Path(argument) for argument in arguments] or [ROOT / source for source in SOURCES]
    try:
        results = [scan(directory) for directory in directories]
    except CheckError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    findings = [finding for _, found in results for finding in found]
    for finding in findings:
        print(finding, file=sys.stderr)
    print(f"{sum(count for count, _ in results)} files scanned, {len(findings)} calls that can panic")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
