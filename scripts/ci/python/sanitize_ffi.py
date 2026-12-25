#!/usr/bin/env python3
"""Run the C ABI and the JNI library under Miri, AddressSanitizer and LeakSanitizer.

usage: sanitize_ffi.py {miri,c-abi,jni}

miri   Runs crates/spikard-ffi/tests/abi_memory.rs under Miri and reports the number of tests.
c-abi  Builds libspikard_ffi with AddressSanitizer and runs the C smoke test and tests/sanitize/ownership.c
       against it. Then plants a leaked string and a use after free and requires a report for each.
jni    Builds libspikard_jni with AddressSanitizer and runs tests/sanitize/ in a JVM: once with planted leaks,
       which must be reported, and once without.

Every command fails when it ran no test. Needs Linux and a nightly toolchain, `miri` with that component;
SANITIZER_TOOLCHAIN names another toolchain. `c-abi` and `jni` need a C compiler with libasan (CC, default `cc`) and
`nm`, `jni` also a JDK. Build output goes to target/sanitize/.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
FFI = ROOT / "crates/spikard-ffi"
JNI_TESTS = ROOT / "crates/spikard-jni/tests/sanitize"
MIRI_TEST = FFI / "tests/abi_memory.rs"
SMOKE_TEST = FFI / "tests/smoke.c"
OWNERSHIP_TEST = FFI / "tests/sanitize/ownership.c"
TARGET_DIR = ROOT / "target/sanitize"
TARGET = f"{platform.machine()}-unknown-linux-gnu"
TOOLCHAIN = f"+{os.environ.get('SANITIZER_TOOLCHAIN', 'nightly')}"
RUST_FLAGS = ["-Zsanitizer=address", "-Cforce-frame-pointers=yes", "-Cdebuginfo=line-tables-only"]

REPORT_EXIT_CODE = 99
# The slow unwinder also walks through code without frame pointers, such as the C dependencies. ~keep
ASAN_OPTIONS = f"detect_leaks=1:exitcode={REPORT_EXIT_CODE}:fast_unwind_on_malloc=0"
# The JVM raises and handles SIGSEGV itself. It also leaks by design, so a leak must not decide the exit code, and
# every frame names its module so that `own_leaks` can tell whose leak it is. ~keep
JVM_ASAN_OPTIONS = (
    "detect_leaks=1:exitcode=0:handle_segv=0:allow_user_segv_handler=1:fast_unwind_on_malloc=0"
    ":stack_trace_format='    #%n %p %F %L %M'"
)
SANITIZER_REPORT = re.compile(r"ERROR: (?:Address|Leak)Sanitizer")
ADDRESS_REPORT = re.compile(r"ERROR: AddressSanitizer")
LEAK = re.compile(r"^(?:Direct|Indirect) leak of [^\n]*\n((?:[ \t]+#\d+ [^\n]*(?:\n|\Z))*)", re.MULTILINE)
SANITIZER_RUNTIME = re.compile(r"\(lib(?:asan|clang_rt\.asan)[^)]*\)")
CHECKS = re.compile(r"^checks: (\d+), failures: 0$", re.MULTILINE)
SMOKE_CHECKS = re.compile(r"^(\d+) checks, 0 failures$", re.MULTILINE)
MIRI_RESULT = re.compile(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored", re.MULTILINE)
RUST_TEST = re.compile(r"^#\[test\]$", re.MULTILINE)
JNI_EXPORT = re.compile(r"\bT (Java_dev_spikard_SpikardBridge_\w+)")


class CheckError(Exception):
    """A check failed or examined nothing."""


def report(message: str) -> None:
    """Print a result, and add it to the summary of the GitHub Actions job."""
    sys.stdout.write(f"{message}\n")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a", encoding="utf-8") as output:
            output.write(f"- {message}\n")


def run(command: list[str | Path], environment: dict[str, str] | None = None, cwd: Path = ROOT) -> tuple[int, str]:
    """Run a command and return its exit code and its output, which is also printed."""
    arguments = [str(argument) for argument in command]
    sys.stdout.write(f"$ {' '.join(arguments)}\n")
    sys.stdout.flush()
    result = subprocess.run(
        arguments,
        cwd=cwd,
        env={**os.environ, **(environment or {})},
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    sys.stdout.write(result.stdout)
    sys.stdout.flush()
    return result.returncode, result.stdout


def must_run(command: list[str | Path], environment: dict[str, str] | None = None) -> str:
    """Run a command that has to succeed and return its output."""
    code, output = run(command, environment)
    if code:
        raise CheckError(f"{command[0]} exited with {code}")
    return output


def checks_run(output: str, pattern: re.Pattern[str] = CHECKS) -> int:
    """The number of checks a test program reported, which has to be positive."""
    match = pattern.search(output)
    if not match or int(match[1]) == 0:
        raise CheckError("the test program did not report a positive number of checks without failures")
    return int(match[1])


def miri_tests_passed(output: str, expected: int) -> int:
    """The number of tests Miri ran, which has to be every test in the source."""
    results = MIRI_RESULT.findall(output)
    passed, failed, ignored = (sum(int(result[column]) for result in results) for column in range(3))
    if expected == 0 or (passed, failed, ignored) != (expected, 0, 0):
        raise CheckError(f"expected {expected} tests to pass, got {passed} passed, {failed} failed, {ignored} ignored")
    return passed


def own_leaks(text: str, libraries: tuple[str, ...]) -> list[str]:
    """The stacks of the leaks that one of the libraries allocated itself.

    A leak that the JVM allocated on behalf of the library has it further down in the stack and does not count, so
    the first frame outside the sanitizer runtime decides.
    """
    own = []
    for stack in LEAK.findall(text):
        frames = [frame for frame in stack.splitlines() if not SANITIZER_RUNTIME.search(frame)]
        if frames and any(library in frames[0] for library in libraries):
            own.append(stack)
    return own


def built_files(messages: str) -> dict[str, list[Path]]:
    """The files cargo built for each library target, from its JSON messages."""
    files: dict[str, list[Path]] = {}
    for line in messages.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") == "compiler-artifact" and "custom-build" not in message["target"]["kind"]:
            names = files.setdefault(message["target"]["name"].replace("-", "_"), [])
            names += [Path(name) for name in message["filenames"]]
    return files


def file_of(files: dict[str, list[Path]], target: str, suffix: str) -> Path:
    """The single file with this suffix that cargo built for a target."""
    found = [path for path in files.get(target, []) if path.suffix == suffix]
    if len(found) != 1:
        raise CheckError(f"cargo built {len(found)} {suffix} files for {target}, expected 1")
    return found[0]


def build_library(package: str) -> dict[str, list[Path]]:
    """Build a package's library with AddressSanitizer and return the files of the whole build."""
    command = ["cargo", TOOLCHAIN, "build", "--locked", "--lib", "--package", package]
    command += ["--target", TARGET, "--target-dir", str(TARGET_DIR), "--message-format", "json-render-diagnostics"]
    sys.stdout.write(f"$ RUSTFLAGS='{' '.join(RUST_FLAGS)}' {' '.join(command)}\n")
    sys.stdout.flush()
    environment = {**os.environ, "RUSTFLAGS": " ".join(RUST_FLAGS)}
    environment.pop("CARGO_ENCODED_RUSTFLAGS", None)
    result = subprocess.run(command, cwd=ROOT, env=environment, stdout=subprocess.PIPE, encoding="utf-8", check=False)
    if result.returncode:
        raise CheckError(f"cargo exited with {result.returncode}")
    return built_files(result.stdout)


def symbols(path: Path, *flags: str) -> str:
    """The symbols of a binary, one per line."""
    command = ["nm", *flags, str(path)]
    result = subprocess.run(command, stdout=subprocess.PIPE, encoding="utf-8", check=False)
    if result.returncode:
        raise CheckError(f"nm cannot read {path}")
    return result.stdout


def require_symbol(path: Path, prefix: str, why: str) -> None:
    """Fail unless a binary imports a symbol with this prefix."""
    if not re.search(rf"\bU {prefix}", symbols(path, "-D", "--undefined-only")):
        raise CheckError(f"{path.name} imports no {prefix}* symbol: {why}")


def compile_c(source: Path, library: Path) -> Path:
    """Compile a C program with AddressSanitizer against the library and the committed header."""
    if not source.is_file():
        raise CheckError(f"{source.relative_to(ROOT)} does not exist")
    program = TARGET_DIR / source.stem
    command: list[str | Path] = [os.environ.get("CC", "cc"), "-std=c17", "-g", "-fno-omit-frame-pointer"]
    command += ["-fsanitize=address", "-pthread", "-I", FFI / "include", source, "-o", program]
    command += ["-L", library.parent, "-lspikard_ffi", f"-Wl,-rpath,{library.parent}"]
    must_run(command)
    require_symbol(program, "spikard_", "the program does not call the library")
    return program


def run_clean(program: Path) -> str:
    """Run a C program that must succeed without a sanitizer report."""
    code, output = run([program], {"ASAN_OPTIONS": ASAN_OPTIONS})
    if code or SANITIZER_REPORT.search(output):
        raise CheckError(f"{program.name} exited with {code}, or a sanitizer reported an error")
    return output


def run_planted(program: Path, defect: str, *expected: str) -> None:
    """Run a C program with a planted defect that the sanitizers must report."""
    code, output = run([program, defect], {"ASAN_OPTIONS": ASAN_OPTIONS})
    missing = [text for text in expected if text not in output]
    if code != REPORT_EXIT_CODE or missing:
        raise CheckError(f"planted {defect} was not detected: exit code {code}, missing {missing}")


def check_miri() -> None:
    """Run the Rust tests of the C ABI under Miri."""
    expected = len(RUST_TEST.findall(MIRI_TEST.read_text(encoding="utf-8")))
    command: list[str | Path] = ["cargo", TOOLCHAIN, "miri", "test", "--locked", "--package", "spikard-ffi"]
    output = must_run([*command, "--test", MIRI_TEST.stem])
    report(f"Miri: {miri_tests_passed(output, expected)} spikard-ffi tests passed")


def check_c_abi() -> None:
    """Run the C programs against an instrumented libspikard_ffi."""
    library = file_of(build_library("spikard-ffi"), "spikard_ffi", ".so")
    require_symbol(library, "__asan_", "it was built without AddressSanitizer")

    ownership = compile_c(OWNERSHIP_TEST, library)
    run_planted(ownership, "leak", "LeakSanitizer: detected memory leaks", "spikard_cors_config_to_json")
    run_planted(ownership, "use-after-free", "AddressSanitizer: heap-use-after-free", "spikard_free_string")
    report("ASan and LSan: found the planted leak and the planted use after free")
    report(f"ASan and LSan: {checks_run(run_clean(ownership))} C ABI checks passed without a report")

    smoke = checks_run(run_clean(compile_c(SMOKE_TEST, library)), SMOKE_CHECKS)
    report(f"ASan and LSan: {smoke} C smoke test checks passed without a report")


def compile_handles(files: dict[str, list[Path]]) -> Path:
    """Compile the library that creates native handles, against the `spikard` build inside libspikard_jni."""
    library = TARGET_DIR / "libspikard_jni_handles.so"
    command: list[str | Path] = ["rustc", TOOLCHAIN, "--edition", "2024", "--crate-type", "cdylib"]
    command += ["--crate-name", "spikard_jni_handles", "--target", TARGET, *RUST_FLAGS]
    command += [JNI_TESTS / "handles.rs", "-o", library, "--extern", f"spikard={file_of(files, 'spikard', '.rlib')}"]
    # The build's own list of files, not a guessed deps/ directory: cargo does not promise its layout. ~keep
    for directory in sorted({path.parent for paths in files.values() for path in paths}):
        command += ["-L", f"dependency={directory}"]
    must_run(command)
    return library


def sanitizer_runtime() -> Path:
    """The libasan that has to be loaded into the JVM before anything else."""
    compiler = os.environ.get("CC", "cc")
    path = Path(must_run([compiler, "-print-file-name=libasan.so"]).strip())
    if not path.is_absolute():
        raise CheckError(f"{compiler} has no libasan.so: install the libasan package of your GCC")
    return path


def run_jvm(classes: Path, libraries: tuple[Path, Path], runtime: Path, *arguments: str) -> tuple[str, list[str]]:
    """Run the JVM test and return its output and the leaks of the native libraries."""
    log = TARGET_DIR / "jvm-asan"
    for old in TARGET_DIR.glob(f"{log.name}.*"):
        old.unlink()
    environment = {"LD_PRELOAD": str(runtime), "ASAN_OPTIONS": f"{JVM_ASAN_OPTIONS}:log_path={log}"}
    command: list[str | Path] = ["java", "-cp", classes, "dev.spikard.HandleLifecycleTest", *libraries, *arguments]
    code, output = run(command, environment, cwd=TARGET_DIR)
    text = "".join(
        path.read_text(encoding="utf-8", errors="replace") for path in sorted(TARGET_DIR.glob(f"{log.name}.*"))
    )
    if ADDRESS_REPORT.search(output + text):
        raise CheckError(f"AddressSanitizer reported an error:\n{text}")
    if code:
        raise CheckError(f"the JVM exited with {code}")
    return output, own_leaks(text, tuple(library.name for library in libraries))


def check_jni() -> None:
    """Create, use and free every kind of handle through an instrumented libspikard_jni."""
    files = build_library("spikard-jni")
    library = file_of(files, "spikard_jni", ".so")
    handles = compile_handles(files)
    for built in (library, handles):
        require_symbol(built, "__asan_", "it was built without AddressSanitizer")
    if not JNI_EXPORT.search(symbols(library, "-D", "--defined-only")):
        raise CheckError(f"{library.name} exports no SpikardBridge method")

    classes = TARGET_DIR / "classes"
    must_run(["javac", "-Xlint:all", "-d", classes, *sorted(JNI_TESTS.glob("dev/spikard/*.java"))])
    runtime = sanitizer_runtime()

    _, leaks = run_jvm(classes, (library, handles), runtime, "leak")
    if not leaks:
        raise CheckError("the planted JNI leak was not detected")
    report("ASan and LSan: found the planted JNI leak")

    output, leaks = run_jvm(classes, (library, handles), runtime)
    count = checks_run(output)
    if leaks:
        raise CheckError(f"{len(leaks)} leaks in the JNI library:\n" + "\n".join(leaks))
    report(f"ASan and LSan: {count} JNI checks passed without a report")


COMMANDS = {"miri": check_miri, "c-abi": check_c_abi, "jni": check_jni}


def main() -> int:
    """Run one check."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("check", choices=COMMANDS)
    arguments = parser.parse_args()
    if sys.platform != "linux":
        parser.error("the sanitizer checks run on Linux only")

    TARGET_DIR.mkdir(parents=True, exist_ok=True)
    try:
        COMMANDS[arguments.check]()
    except CheckError as error:
        report(f"{arguments.check} failed: {error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
