"""Check that every C string the Go binding allocates has a matching free.

A `C.CString` call must be bound to a variable, and the same function must free that variable with
`C.free(unsafe.Pointer(name))`. An `//export` callback may instead return the string to C; the file
then needs an exported function that frees its `*C.char` parameter.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

GO_PACKAGE = Path(__file__).resolve().parents[3] / "packages" / "go"

_ALLOCATION = re.compile(r"\bC\.CString\(")
_BOUND_ALLOCATION = re.compile(r"^\s*(\w+)\s*:?=\s*C\.CString\(")
_FREE = re.compile(r"\bC\.free\(unsafe\.Pointer\((\w+)\)\)")
_FUNCTION = re.compile(r"^func\b")
_C_STRING_PARAMETER = re.compile(r"\b(\w+) \*C\.char\b")


@dataclass(frozen=True)
class Function:
    """One top-level Go function: its first line, its lines and whether C can call it."""

    line: int
    lines: list[str]
    exported_to_c: bool


@dataclass
class Report:
    """The counts and problems of one file."""

    allocations: int = 0
    matched: int = 0
    problems: list[str] = field(default_factory=list)


def functions(source: str) -> list[Function]:
    """Split gofmt-formatted source into its top-level functions."""
    found: list[Function] = []
    lines = source.splitlines()
    index = 0
    while index < len(lines):
        if not _FUNCTION.match(lines[index]):
            index += 1
            continue
        end = index
        if not lines[index].endswith("}"):
            while end + 1 < len(lines) and lines[end] != "}":
                end += 1
        exported = index > 0 and lines[index - 1].startswith("//export ")
        found.append(Function(index + 1, lines[index : end + 1], exported))
        index = end + 1
    return found


def _frees_its_parameter(function: Function) -> bool:
    parameters = set(_C_STRING_PARAMETER.findall(function.lines[0].split(")", 1)[0]))
    return any(name in parameters for line in function.lines for name in _FREE.findall(line))


def check_source(source: str) -> Report:
    """Count the C string allocations in Go source and match each one with its free."""
    report = Report()
    source_functions = functions(source)
    returned_strings_are_freed = any(
        function.exported_to_c and _frees_its_parameter(function) for function in source_functions
    )
    for function in source_functions:
        for offset, line in enumerate(function.lines):
            allocations = len(_ALLOCATION.findall(line.split("//", 1)[0]))
            if not allocations:
                continue
            report.allocations += allocations
            where = function.line + offset
            bound = _BOUND_ALLOCATION.match(line)
            if bound is None or allocations > 1:
                report.problems.append(f"{where}: C.CString is not bound to a variable, so nothing can free it")
                continue
            name = bound.group(1)
            rest = function.lines[offset + 1 :]
            if any(name in _FREE.findall(later) for later in rest):
                report.matched += 1
            elif function.exported_to_c and any(later.strip() == f"return {name}" for later in rest):
                if returned_strings_are_freed:
                    report.matched += 1
                else:
                    report.problems.append(f"{where}: {name} is returned to C, but no exported function frees it")
            else:
                report.problems.append(f"{where}: {name} is never freed")
    outside = len(_ALLOCATION.findall(source)) - report.allocations
    commented = sum(len(_ALLOCATION.findall(line.split("//", 1)[1])) for line in source.splitlines() if "//" in line)
    if outside > commented:
        report.problems.append(f"{outside - commented} C.CString call(s) outside a top-level function")
    return report


def check_package(package: Path) -> int:
    """Print the counts of each file in `package` and return the process exit code."""
    allocations = matched = 0
    problems: list[str] = []
    for path in sorted(package.glob("*.go")):
        report = check_source(path.read_text(encoding="utf-8"))
        if not report.allocations and not report.problems:
            continue
        print(f"{path.name}: {report.allocations} C.CString, {report.matched} matching frees")
        allocations += report.allocations
        matched += report.matched
        problems.extend(f"{path.name}:{problem}" for problem in report.problems)
    print(f"total: {allocations} C.CString, {matched} matching frees")
    if not allocations:
        problems.append(f"{package}: found no C.CString call, so the check examined nothing")
    for problem in problems:
        print(f"error: {problem}", file=sys.stderr)
    return 1 if problems or matched != allocations else 0


def main() -> int:
    """Check `packages/go`, or the package directory given as the only argument."""
    return check_package(Path(sys.argv[1]) if len(sys.argv) > 1 else GO_PACKAGE)


if __name__ == "__main__":
    sys.exit(main())
