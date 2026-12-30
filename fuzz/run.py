#!/usr/bin/env python3
# ruff: noqa: T201
"""Run the cargo-fuzz targets and fail when one finds a crash or does no work.

usage: fuzz/run.py [--seconds N] [--planted-bug | --check] [target ...]

Without a target it runs every target in fuzz/Cargo.toml.

--check        Only check the inputs of a run: every target has seeds, no seed trips the planted bug, and the
               ffi_strings target calls every C ABI entry point that takes a string. Builds nothing.
--planted-bug  Build with one deliberate panic in each target and require every target to find it, which shows
               that the target reaches that parser and that a crash there is reported. It says nothing about the
               other code a target calls; README.md names what each plant covers.

Needs cargo-fuzz and a nightly toolchain; FUZZ_TOOLCHAIN names another one. Crashing inputs are written to
fuzz/artifacts/<target>/ and the output of each run to fuzz/artifacts/<target>.log.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

FUZZ = Path(__file__).resolve().parent
REPOSITORY = FUZZ.parent
FFI_SOURCES = REPOSITORY / "crates/spikard-ffi/src"
FFI_TARGET = FUZZ / "fuzz_targets/ffi_strings.rs"
PLANT_BYTE = b"~"
PLANT_MESSAGE = "planted bug:"
EXTERN_FUNCTION = re.compile(r'extern "C" fn (spikard_\w+)\((.*?)\)(?: -> [^{,]+)? \{', re.DOTALL)
# The parameters of a callback belong to the callback, not to the entry point that takes it. ~keep
CALLBACK_PARAMETERS = re.compile(r'extern "C" fn\([^()]*\)')
STRING_PARAMETER = re.compile(r"\w+: \*const (?:std::ffi::)?c_char")
EXECUTED = re.compile(r"stat::number_of_executed_units:\s*(\d+)")
LOG_TAIL_LINES = 60


def fuzz_targets() -> list[str]:
    """Every target in fuzz/Cargo.toml, the list `cargo fuzz list` prints."""
    manifest = tomllib.loads((FUZZ / "Cargo.toml").read_text(encoding="utf-8"))
    return sorted(target["name"] for target in manifest.get("bin", []))


def seed_errors(target: str) -> list[str]:
    """Print the number of seeds a target has, and return what is wrong with them."""
    directory = FUZZ / "seeds" / target
    seeds = sorted(path for path in directory.glob("*") if path.is_file())
    print(f"{target}: {len(seeds)} seeds")
    if not seeds:
        return [f"{target}: no seeds in {directory}"]
    return [
        f"{path}: contains {PLANT_BYTE.decode()}, so --planted-bug would crash on it without fuzzing"
        for path in seeds
        if PLANT_BYTE in path.read_bytes()
    ]


def ffi_errors() -> list[str]:
    """One error for each string-taking C ABI entry point that the ffi_strings target does not call."""
    source = "".join(path.read_text(encoding="utf-8") for path in sorted(FFI_SOURCES.glob("*.rs")))
    entry_points = sorted(
        name
        for name, parameters in EXTERN_FUNCTION.findall(source)
        if STRING_PARAMETER.search(CALLBACK_PARAMETERS.sub("", parameters))
    )
    called = set(re.findall(r"spikard_\w+", FFI_TARGET.read_text(encoding="utf-8")))
    print(f"ffi_strings: {len(entry_points)} C ABI entry points take a string")
    if not entry_points:
        return [f"{FFI_SOURCES}: found no entry point that takes a string"]
    return [f"{FFI_TARGET}: does not call {name}" for name in entry_points if name not in called]


def run_target(target: str, seconds: int, *, planted: bool) -> str | None:
    """Fuzz one target and return why it failed, or None."""
    artifacts = FUZZ / "artifacts"
    artifacts.mkdir(exist_ok=True)
    log = artifacts / f"{target}{'.planted' if planted else ''}.log"
    with tempfile.TemporaryDirectory() as scratch:
        # A planted crash must not land among the real ones, nor its inputs in the kept corpus. ~keep
        corpus = Path(scratch) if planted else FUZZ / "corpus" / target
        corpus.mkdir(parents=True, exist_ok=True)
        command = ["cargo", f"+{os.environ.get('FUZZ_TOOLCHAIN', 'nightly')}", "fuzz", "run"]
        command += ["--features", "planted-bug"] if planted else []
        command += [target, str(corpus), str(FUZZ / "seeds" / target), "--"]
        command += [f"-max_total_time={seconds}", "-timeout=10", "-rss_limit_mb=4096", "-print_final_stats=1"]
        command += [f"-artifact_prefix={scratch}/"] if planted else []
        with log.open("wb") as output:
            result = subprocess.run(command, cwd=REPOSITORY, stdout=output, stderr=subprocess.STDOUT, check=False)

    text = log.read_text(encoding="utf-8", errors="replace")
    executed = EXECUTED.search(text)
    count = int(executed[1]) if executed else 0
    print(f"{target}: exit {result.returncode}, {count} inputs executed, log in {log}")
    if planted:
        failure = None if result.returncode and PLANT_MESSAGE in text else "did not find the planted bug"
    elif result.returncode:
        failure = "crashed or did not build"
    else:
        failure = None if count else "executed no input"
    if failure:
        print("\n".join(text.splitlines()[-LOG_TAIL_LINES:]))
    return failure


def main() -> int:
    """Check the inputs, then run the selected targets."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--seconds", type=int, default=60, help="time budget for each target (default: 60)")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="check the inputs of a run and build nothing")
    mode.add_argument("--planted-bug", action="store_true", help="require every target to find a planted bug")
    parser.add_argument("targets", nargs="*", metavar="target")
    arguments = parser.parse_args()

    known = fuzz_targets()
    if arguments.seconds < 1:
        parser.error("--seconds must be positive: libFuzzer reads 0 as no limit")
    if unknown := sorted(set(arguments.targets) - set(known)):
        parser.error(f"unknown target: {', '.join(unknown)}")
    targets = arguments.targets or known
    if not targets:
        print("fuzz/Cargo.toml declares no target", file=sys.stderr)
        return 1

    errors = [error for target in targets for error in seed_errors(target)]
    if "ffi_strings" in targets:
        errors += ffi_errors()
    if not errors and not arguments.check:
        for target in targets:
            if failure := run_target(target, arguments.seconds, planted=arguments.planted_bug):
                errors.append(f"{target}: {failure}")

    for error in errors:
        print(error, file=sys.stderr)
    print(f"{len(targets)} targets, {len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
