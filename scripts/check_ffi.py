#!/usr/bin/env python3
"""Check the C ABI of crates/spikard-ffi: its header, the committed copies of it, and a C program that uses it.

Commands:

  header   apply the rules below to the committed header
  drift    regenerate the header through cargo and compare every committed copy with HEAD
  smoke    compile crates/spikard-ffi/tests/smoke.c against the header and a built library, and run it
  callers  compare the Java and C# declarations of the registration functions with the header
  abi      run a program that loads a binding against a library with another ABI version, which must fail

Rules on the header:

  no-constructor       a type with a `_free` function has a function that creates it: a constructor, or a
                       getter whose comment says that its handle must be freed with that function
  unused-declaration   a forward-declared struct is used by at least one other declaration

Every command prints how much it examined and fails when that is nothing.
"""

from __future__ import annotations

import argparse
import contextlib
import io
import json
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
HANDLE = "SpikardHandle"

COMMENT = re.compile(r"/\*.*?\*/|//[^\n]*", re.DOTALL)
PREPROCESSOR = re.compile(r"^[ \t]*#[^\n]*$", re.MULTILINE)
FUNCTION = re.compile(r"(?P<returns>[\w \t*]+?)\b(?P<name>spikard_\w+)\s*\((?P<parameters>[^;{}]*)\)\s*;")
STRUCT_DECLARATION = re.compile(r"\btypedef\s+struct\s+(\w+)\s+\1\s*;")
JAVA_LAYOUTS = r"FunctionDescriptor\.of\((?P<layouts>(?:[^()]|\([^()]*\))*)\)"
JAVA_DESCRIPTOR = re.compile(rf"\bFunctionDescriptor\s+(?P<name>\w+)\s*=\s*{JAVA_LAYOUTS}")
# A function name, then either the name of a descriptor or the next descriptor in the text. ~keep
JAVA_FUNCTION = re.compile(
    rf"\"(?P<name>spikard_\w+)\"(?:\s*,\s*(?P<descriptor>[A-Z_]+)\s*\)|(?:(?!\"spikard_).)*?{JAVA_LAYOUTS})", re.DOTALL
)
CSHARP_FUNCTION = re.compile(r"\bextern\s+\w+\s+(?P<name>spikard_\w+)\s*\((?P<parameters>[^;]*)\)\s*;")
# A documented function that returns a handle. Its comment cannot run into the next one. ~keep
DOCUMENTED_HANDLE = re.compile(rf"/\*\*(?P<comment>(?:(?!\*/).)*)\*/\s*{HANDLE}\s+spikard_\w+\s*\(", re.DOTALL)
OWNED_BY_CALLER = re.compile(r"must be freed with `(spikard_\w+_free)`")
ABI_FUNCTION = "spikard_abi_version"
OTHER_ABI_CALL = "called the library with another ABI version: "
ABI_VERSION = re.compile(r"^#define SPIKARD_ABI_VERSION (\d+)$", re.MULTILINE)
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


def documented_owners(text: str) -> set[str]:
    """Return the `_free` functions that the comment of a function which returns a handle names.

    A field getter takes the handle of the owner of the field, so only its comment tells which type its
    result has.
    """
    return {name for match in DOCUMENTED_HANDLE.finditer(text) for name in OWNED_BY_CALLER.findall(match["comment"])}


def missing_constructors(functions: list[Function], owned: set[str]) -> list[str]:
    """Return the `_free` functions whose argument no function of the header can create.

    `owned` holds the `_free` functions that a documented getter hands a value to.
    """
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
            created = function.name in owned or any(name.startswith(f"{stem}_") for name in creators)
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
        f"no-constructor: {name} frees a type that no function creates"
        for name in missing_constructors(functions, documented_owners(text))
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
        depth += (character in "([<") - (character in ")]>")
        count += character == "," and depth == 0
    return count


def java_declarations(code: str) -> list[tuple[str, int]]:
    """Return the name and the parameter count of each C function that Java code links."""
    descriptors = {match["name"]: match["layouts"] for match in JAVA_DESCRIPTOR.finditer(code)}
    declarations = []
    for match in JAVA_FUNCTION.finditer(code):
        layouts = match["layouts"] or descriptors.get(match["descriptor"])
        if layouts:
            # The first layout is the return type. ~keep
            declarations.append((match["name"], parameter_count(layouts) - 1))
    return declarations


def csharp_declarations(code: str) -> list[tuple[str, int]]:
    """Return the name and the parameter count of each C function that C# code imports."""
    return [(match["name"], parameter_count(match["parameters"])) for match in CSHARP_FUNCTION.finditer(code)]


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
    sources = (
        (Path("packages/java/src/main"), ".java", java_declarations),
        (Path("packages/csharp/src"), ".cs", csharp_declarations),
    )
    for directory, suffix, declarations in sources:
        declared = 0
        for path in sorted((root / directory).rglob(f"*{suffix}")):
            for name, count in declarations(COMMENT.sub("", path.read_text(encoding="utf-8"))):
                if name not in expected:
                    continue
                declared += 1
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


def c_compiler() -> str:
    """Return the C compiler."""
    compiler = os.environ.get("CC") or shutil.which("cc")
    if not compiler:
        message = "no C compiler; set CC"
        raise CheckError(message)
    return compiler


def run_smoke(root: Path, library_dir: Path, include_dir: Path) -> int:
    """Compile and run the smoke test and return the exit status."""
    library_dir = library_dir.resolve()
    if not any((library_dir / f"lib{LIBRARY}{suffix}").is_file() for suffix in (".so", ".dylib")):
        message = f"no shared library lib{LIBRARY} in {library_dir}; run `mise run rust:ffi:build`"
        raise CheckError(message)
    compiler = c_compiler()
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


def smoke(root: Path, library_dir: Path, include_dir: Path) -> int:
    """Run the smoke test, and keep its result for the support matrix if E2E_REPORTS names a directory.

    The files are those that suite_counts.py keeps for a suite, under `ffi`.
    """
    kept = os.environ.get("E2E_REPORTS")
    if not kept:
        return run_smoke(root, library_dir, include_dir)
    output = io.StringIO()
    status, problems = 1, []
    try:
        with contextlib.redirect_stdout(output):
            status = run_smoke(root, library_dir, include_dir)
    except CheckError as error:
        problems.append(str(error))
        raise
    finally:
        print(output.getvalue(), end="")
        target = Path(kept) / "ffi"
        target.mkdir(parents=True, exist_ok=True)
        (target / "output.log").write_text(output.getvalue(), encoding="utf-8")
        result = {"status": status, "problems": problems}
        (target / "run.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    return status


def write_other_library(directory: Path, header: str, version: int) -> Path:
    """Build a library that has the names of the header and reports an ABI version.

    Every other function names itself and aborts, because a binding must check the version first.
    """
    names = sorted({function.name for function in parse_functions(header)} - {ABI_FUNCTION})
    source = directory / "other.c"
    stubs = "".join(f'void {name}(void) {{ refuse("{name}"); }}\n' for name in names)
    source.write_text(
        "#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n"
        f'static void refuse(const char *name) {{ fprintf(stderr, "{OTHER_ABI_CALL}%s\\n", name); abort(); }}\n'
        f"uint32_t {ABI_FUNCTION}(void) {{ return {version}; }}\n{stubs}",
        encoding="utf-8",
    )
    library = directory / f"lib{LIBRARY}{'.dylib' if sys.platform == 'darwin' else '.so'}"
    if run([c_compiler(), "-shared", "-fPIC", "-o", str(library), str(source)], ROOT).returncode != 0:
        message = f"the library with ABI version {version} does not compile"
        raise CheckError(message)
    return library


def check_abi(root: Path, command: list[str]) -> int:
    """Run a program with a library of another ABI version and return the exit status.

    The program must fail with a message that names both versions, and call no other function.
    """
    header = (root / HEADER).read_text(encoding="utf-8")
    declared = ABI_VERSION.search(header)
    if not declared or not command:
        message = f"{HEADER}: no SPIKARD_ABI_VERSION" if command else "no program; pass it after --"
        raise CheckError(message)
    binding = int(declared[1])
    other = binding + 1
    with tempfile.TemporaryDirectory() as directory:
        library = write_other_library(Path(directory), header, other)
        variables = {
            "SPIKARD_FFI_LIB_PATH": str(library),
            "LD_LIBRARY_PATH": directory,
            "DYLD_LIBRARY_PATH": directory,
            "CGO_LDFLAGS": f"-L{directory} -Wl,-rpath,{directory}",
        }
        command = [argument.replace("{library_dir}", directory) for argument in command]
        result = subprocess.run(
            command,
            cwd=Path.cwd(),
            env={**os.environ, **variables},
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            check=False,
        )
    message = f"has ABI version {other}, but this binding needs ABI version {binding}"
    called = OTHER_ABI_CALL in result.stdout
    if result.returncode != 0 and not called and message in " ".join(result.stdout.split()):
        print(f"rejected the library with ABI version {other}")
        return 0
    print(result.stdout, end="")
    print(f"status {result.returncode}; expected a failure with the text: {message}")
    if called:
        print("the program used the library in spite of its ABI version")
    return 1


def main(arguments: list[str] | None = None) -> int:
    """Run the command line."""
    parser = argparse.ArgumentParser(description="Check the C ABI of spikard-ffi")
    commands = parser.add_subparsers(dest="command", required=True)
    header = commands.add_parser("header", help="apply the rules to the header")
    header.add_argument("path", nargs="?", type=Path, default=ROOT / HEADER)
    commands.add_parser("drift", help="regenerate the header and compare the committed copies")
    commands.add_parser("callers", help="compare the Java and C# declarations with the header")
    abi = commands.add_parser("abi", help="run a program with a library of another ABI version")
    abi.add_argument("program", nargs="*", help="the program after --; {library_dir} is the directory of the library")
    smoke_parser = commands.add_parser("smoke", help="compile and run the C smoke test")
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    smoke_parser.add_argument("--library-dir", type=Path, default=target / "release")
    options = parser.parse_args(arguments)
    try:
        if options.command == "header":
            return check_header(options.path)
        if options.command == "drift":
            return check_drift(ROOT)
        if options.command == "callers":
            return check_callers(ROOT)
        if options.command == "abi":
            return check_abi(ROOT, options.program)
        return smoke(ROOT, options.library_dir, ROOT / HEADER.parent)
    except CheckError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
