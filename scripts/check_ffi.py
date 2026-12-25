#!/usr/bin/env python3
"""Check the C ABI of crates/spikard-ffi: its header, the committed copies of it, and a C program that uses it.

Commands:

  header   apply the rules below to the committed header
  drift    regenerate the header through cargo and compare every committed copy with HEAD
  smoke    compile crates/spikard-ffi/tests/smoke.c against the header and a built library, and run it
  callers  compare the Java and C# declarations of the registration functions with the header

Rules on the header:

  no-constructor       a type with a `_free` function has a function that creates it
  unused-declaration   a forward-declared struct is used by at least one other declaration

Every command prints how much it examined and fails when that is nothing.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[1]
CRATE = Path("crates/spikard-ffi")
HEADER_NAME = "spikard.h"
HEADER = CRATE / "include" / HEADER_NAME
# build.rs writes both copies; no other copy may be tracked, because nothing would refresh it. ~keep
HEADER_COPIES = (HEADER, Path("packages/go/include") / HEADER_NAME)
SMOKE_SOURCE = CRATE / "tests" / "smoke.c"
LIBRARY = "spikard_ffi"
HANDLE = "SPIKARDAlefHandle"

COMMENT = re.compile(r"/\*.*?\*/|//[^\n]*", re.DOTALL)
PREPROCESSOR = re.compile(r"^[ \t]*#[^\n]*$", re.MULTILINE)
FUNCTION = re.compile(r"(?P<returns>[\w \t*]+?)\b(?P<name>spikard_\w+)\s*\((?P<parameters>[^;{}]*)\)\s*;")
STRUCT_DECLARATION = re.compile(r"\btypedef\s+struct\s+(\w+)\s+\1\s*;")
# Where Java and C# declare C functions: the directory, the file suffix and the form of a declaration. ~keep
HOST_SOURCES = (
    (
        Path("packages/java/src/main"),
        ".java",
        re.compile(
            r"\.find\(\"(?P<name>spikard_\w+)\"\)(?:(?!\.find\(\"spikard_).)*?"
            r"FunctionDescriptor\.of\((?P<parameters>[^;]*)\)\s*;",
            re.DOTALL,
        ),
    ),
    (
        Path("packages/csharp/src"),
        ".cs",
        re.compile(r"\bextern\s+\w+\s+(?P<name>spikard_\w+)\s*\((?P<parameters>[^;]*)\)\s*;"),
    ),
)
SMOKE_RESULT = re.compile(r"^(\d+) checks, 0 failures$", re.MULTILINE)


class CheckError(Exception):
    """The check could not run, or had nothing to examine."""


class Function(NamedTuple):
    """One function declaration of the header, with collapsed whitespace."""

    returns: str
    name: str
    parameters: str


def strip_header(text: str) -> str:
    """Remove comments and preprocessor lines."""
    return PREPROCESSOR.sub("", COMMENT.sub("", text))


def parse_functions(text: str) -> list[Function]:
    """Return the function declarations of a header."""
    return [
        Function(*(" ".join(match[group].split()) for group in ("returns", "name", "parameters")))
        for match in FUNCTION.finditer(strip_header(text))
    ]


def missing_constructors(functions: list[Function]) -> list[str]:
    """Return the `_free` functions whose argument no function of the header can create."""
    creators = [
        function.name for function in functions if function.returns == HANDLE and HANDLE not in function.parameters
    ]
    returns = {function.name: function.returns for function in functions}
    missing = []
    for function in functions:
        stem = function.name.removesuffix("_free")
        if stem == function.name:
            continue
        if function.parameters.startswith("char *"):
            # Frees the string that the function named by the stem returns. ~keep
            created = returns.get(stem) == "char *"
        else:
            created = any(name.startswith(f"{stem}_") for name in creators)
        if not created:
            missing.append(function.name)
    return missing


def unused_declarations(text: str) -> list[str]:
    """Return the forward-declared structs that no other declaration names."""
    code = strip_header(text)
    rest = STRUCT_DECLARATION.sub("", code)
    return [name for name in STRUCT_DECLARATION.findall(code) if not re.search(rf"\b{name}\b", rest)]


def check_header(path: Path) -> int:
    """Apply the rules to a header and return the exit status."""
    text = path.read_text(encoding="utf-8")
    functions = parse_functions(text)
    free_functions = [function for function in functions if function.name.endswith("_free")]
    if not free_functions:
        message = f"{path}: no `_free` function among {len(functions)} functions"
        raise CheckError(message)
    problems = [
        f"no-constructor: {name} frees a type that no function creates" for name in missing_constructors(functions)
    ]
    problems += [f"unused-declaration: struct {name}" for name in unused_declarations(text)]
    print(f"{path}: {len(functions)} functions, {len(free_functions)} `_free` functions, {len(problems)} problems")
    for problem in problems:
        print(f"  {problem}")
    return 1 if problems else 0


def parameter_count(parameters: str) -> int:
    """Return the number of parameters of a C or C# declaration; a function pointer is one parameter."""
    if parameters.strip() in ("", "void"):
        return 0
    depth, count = 0, 1
    for character in parameters:
        depth += (character in "([") - (character in ")]")
        count += character == "," and depth == 0
    return count


def check_callers(root: Path) -> int:
    """Compare the parameter counts in the Java and C# bindings with the header and return the exit status.

    Go and Zig compile against the header. Java and C# declare each function again, so a parameter that is
    missing there, such as `context_free`, fails neither the build nor the lookup: the library reads
    garbage.
    """
    expected = {
        function.name: parameter_count(function.parameters)
        for function in parse_functions((root / HEADER).read_text(encoding="utf-8"))
        if "context_free" in function.parameters
    }
    if not expected:
        message = f"{HEADER}: no function takes `context_free`"
        raise CheckError(message)
    examined = 0
    problems = []
    for directory, suffix, declaration in HOST_SOURCES:
        declared = 0
        for path in sorted((root / directory).rglob(f"*{suffix}")):
            for match in declaration.finditer(COMMENT.sub("", path.read_text(encoding="utf-8"))):
                name, parameters = match["name"], match["parameters"]
                if name not in expected:
                    continue
                declared += 1
                # The first layout of a Java function descriptor is the return type. ~keep
                count = parameters.count("ValueLayout.") - 1 if suffix == ".java" else parameter_count(parameters)
                if count != expected[name]:
                    problems.append(f"{path.relative_to(root)}: {name} has {count} parameters, not {expected[name]}")
        if declared == 0:
            message = f"{directory}: no {suffix} file declares a registration function"
            raise CheckError(message)
        examined += declared
    print(f"{examined} declarations examined, {len(problems)} problems")
    for problem in problems:
        print(f"  {problem}")
    return 1 if problems else 0


def run(command: list[str], root: Path, **variables: str) -> subprocess.CompletedProcess[str]:
    """Run a command in the repository; standard error stays visible."""
    environment = {**os.environ, **variables}
    return subprocess.run(command, cwd=root, env=environment, stdout=subprocess.PIPE, text=True, check=False)


def tracked_headers(root: Path) -> set[Path]:
    """Return every tracked file with the name of the header."""
    listing = run(["git", "ls-files", "-z", "--", f":(glob)**/{HEADER_NAME}"], root)
    if listing.returncode != 0:
        message = "git ls-files failed"
        raise CheckError(message)
    return {Path(name) for name in listing.stdout.split("\0") if name}


def file_identity(path: Path) -> tuple[int, int] | None:
    """Return a value that changes when the build script replaces the file."""
    if not path.is_file():
        return None
    status = path.stat()
    return status.st_ino, status.st_mtime_ns


def check_drift(root: Path) -> int:
    """Regenerate the header, compare the committed copies with HEAD and return the exit status."""
    tracked = tracked_headers(root)
    if tracked != set(HEADER_COPIES):
        message = (
            f"tracked copies of {HEADER_NAME}: {sorted(map(str, tracked))}, expected {sorted(map(str, HEADER_COPIES))}"
        )
        raise CheckError(message)

    # A cached build script does not run again for a change to the header alone. ~keep
    os.utime(root / CRATE / "cbindgen.toml")
    before = {path: file_identity(root / path) for path in HEADER_COPIES}
    build = run(["cargo", "build", "--locked", "-p", "spikard-ffi"], root, ALEF_EXPORT_GENERATED_HEADERS="1")
    if build.returncode != 0:
        message = "the spikard-ffi build failed"
        raise CheckError(message)

    drifted = 0
    for path in HEADER_COPIES:
        if file_identity(root / path) in (None, before[path]):
            message = f"{path}: the build did not write it, so there is nothing to compare"
            raise CheckError(message)
        difference = run(["git", "diff", "--exit-code", "HEAD", "--", str(path)], root)
        if difference.returncode not in (0, 1):
            message = f"git diff failed for {path}"
            raise CheckError(message)
        drifted += difference.returncode
        print(f"compared {path}: {'differs from HEAD' if difference.returncode else 'up to date'}")
        print(difference.stdout, end="")
    print(f"{len(HEADER_COPIES)} copies compared, {drifted} differ")
    if drifted:
        print("Commit the regenerated files; `mise run version:sync` and this command both write them.")
    return 1 if drifted else 0


def run_smoke(root: Path, library_dir: Path, include_dir: Path) -> int:
    """Compile and run the smoke test and return the exit status."""
    library_dir = library_dir.resolve()
    if not any((library_dir / f"lib{LIBRARY}{suffix}").is_file() for suffix in (".so", ".dylib")):
        message = f"no shared library lib{LIBRARY} in {library_dir}; run `mise run rust:ffi:build`"
        raise CheckError(message)
    compiler = os.environ.get("CC") or shutil.which("cc")
    if not compiler:
        message = "no C compiler; set CC"
        raise CheckError(message)
    with tempfile.TemporaryDirectory() as directory:
        program = str(Path(directory) / "smoke")
        command = [
            compiler,
            "-std=c11",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-pthread",
            f"-I{include_dir}",
            str(root / SMOKE_SOURCE),
        ]
        command += ["-o", program, f"-L{library_dir}", f"-l{LIBRARY}", f"-Wl,-rpath,{library_dir}"]
        if run(command, root).returncode != 0:
            print(f"{SMOKE_SOURCE} does not compile against {include_dir / HEADER_NAME}")
            return 1
        result = run([program], root)
    print(result.stdout, end="")
    if result.returncode != 0:
        print(f"the smoke test ended with status {result.returncode}")
        return 1
    passed = SMOKE_RESULT.search(result.stdout)
    if not passed or int(passed[1]) == 0:
        message = "the smoke test ran no checks"
        raise CheckError(message)
    return 0


def main(arguments: list[str] | None = None) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description="Check the C ABI of spikard-ffi")
    commands = parser.add_subparsers(dest="command", required=True)
    header = commands.add_parser("header", help="apply the rules to the header")
    header.add_argument("path", nargs="?", type=Path, default=ROOT / HEADER)
    commands.add_parser("drift", help="regenerate the header and compare the committed copies")
    commands.add_parser("callers", help="compare the Java and C# declarations with the header")
    smoke = commands.add_parser("smoke", help="compile and run the C smoke test")
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    smoke.add_argument("--library-dir", type=Path, default=target / "release")
    options = parser.parse_args(arguments)
    try:
        if options.command == "header":
            return check_header(options.path)
        if options.command == "drift":
            return check_drift(ROOT)
        if options.command == "callers":
            return check_callers(ROOT)
        return run_smoke(ROOT, options.library_dir, ROOT / HEADER.parent)
    except CheckError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
