#!/usr/bin/env python3
"""Benchmark the handler bridge of a binding: a request into the host language and its response back.

Builds an extension in release mode that contains the generated bridge, then calls the bridge from Rust
with criterion and from the host with the benchmark tool of the language. Both compare it with the same
handler written in Rust. `binding-conversion` (next to this file) defines the cases and checks the responses.

Usage (`mise run bench:binding:python -- <arguments>` passes them on):
    python3 tools/benchmark-harness/bindings/run.py python|node [--smoke] [--table FILE] [--profile dev]

`--smoke` calls everything once and measures nothing. `--profile dev` must fail: it shows that a debug build
is refused.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable, Mapping, Sequence

REPO_ROOT = Path(__file__).resolve().parents[3]
OUTPUT = REPO_ROOT / "target/binding-conversion"

CASES = ("1kb_5_headers", "1kb_50_headers", "100kb_5_headers", "100kb_50_headers")
SIDES = ("direct", "bridge")
EXPECTED = frozenset(f"{side}/{case}" for side in SIDES for case in CASES)

PYTHON_BENCHES = REPO_ROOT / "packages/python/benches"
NODE_PACKAGE = REPO_ROOT / "crates/spikard-node"
VITEST = REPO_ROOT / "e2e/node/node_modules/.bin/vitest"

UNITS = {"ps": 1e-3, "ns": 1.0, "µs": 1e3, "us": 1e3, "ms": 1e6, "s": 1e9}
DURATION = r"[\d.]+ (?:ps|ns|µs|us|ms|s)"
# "<id>  time:   [<low> <estimate> <high>]". An id longer than 23 characters is on the line before.
MEASURED = re.compile(rf"^(?P<id>\S+)?\s+time:\s+\[{DURATION} (?P<value>[\d.]+) (?P<unit>\S+) {DURATION}\]")


class BenchError(Exception):
    """A benchmark did not run, or not all of them did."""


@dataclass(frozen=True)
class Binding:
    """How to build a binding's extension and start its benches."""

    package: str
    example: str
    features: tuple[str, ...]
    installed_as: str
    criterion: Callable[[Path], tuple[list[str], dict[str, str]]]
    host: Callable[[Path, Path, bool], tuple[list[str], dict[str, str]]]
    read_host_report: Callable[[Path], list[str]]


def python_environment(extension: Path) -> dict[str, str]:
    """Let the interpreter find the extension and the handler."""
    return {"PYTHONPATH": os.pathsep.join([str(extension.parent), str(PYTHON_BENCHES)])}


def python_criterion(extension: Path) -> tuple[list[str], dict[str, str]]:
    """Start the criterion benches in an interpreter."""
    return [sys.executable, str(PYTHON_BENCHES / "run_criterion.py")], python_environment(extension)


def python_host(extension: Path, report: Path, smoke: bool) -> tuple[list[str], dict[str, str]]:
    """Start pytest-benchmark."""
    mode = "--benchmark-disable" if smoke else "--benchmark-only"
    command = [sys.executable, "-m", "pytest", str(PYTHON_BENCHES), mode, f"--junitxml={report}"]
    return command, python_environment(extension)


def read_junit(report: Path) -> list[str]:
    """Return the benches that passed according to pytest, as `side/case`."""
    names = []
    for test in ET.parse(report).getroot().iter("testcase"):  # noqa: S314 - pytest just wrote it
        if all(child.tag not in {"skipped", "failure", "error"} for child in test):
            parameters = re.fullmatch(r"test_conversion\[(.+)\]", test.get("name", ""))
            names.append(parameters[1] if parameters else test.get("name", ""))
    return [bench_name(name.split("-")) for name in names]


def bench_name(parameters: Sequence[str]) -> str:
    """Order the parameters of a test, which pytest names in the order of its decorators."""
    return "/".join(sorted(parameters, key=lambda parameter: parameter not in SIDES))


def node_criterion(extension: Path) -> tuple[list[str], dict[str, str]]:
    """Start the criterion benches in Node."""
    return ["node", str(NODE_PACKAGE / "benches/run-criterion.mts")], {"SPIKARD_BENCH_ADDON": str(extension)}


def node_host(extension: Path, report: Path, smoke: bool) -> tuple[list[str], dict[str, str]]:
    """Start vitest, which the workspace installs for the e2e suite."""
    if not VITEST.exists():
        message = f"{VITEST.relative_to(REPO_ROOT)} is missing; run `pnpm install`"
        raise BenchError(message)
    command = [str(VITEST), "bench", "--run", "--root", str(NODE_PACKAGE)]
    command += ["--reporter=default", "--reporter=json", f"--outputFile.json={report}"]
    return command, {"SPIKARD_BENCH_ADDON": str(extension), **({"SPIKARD_BENCH_SMOKE": "1"} if smoke else {})}


def read_vitest(report: Path) -> list[str]:
    """Return the benches that completed according to vitest, as `side/case`."""
    return [
        f"{task['name']}/{test['title']}"
        for file in json.loads(report.read_text(encoding="utf-8"))["testResults"]
        for test in file["assertionResults"]
        if test["status"] == "passed"
        for benchmark in test["benchmarks"]
        for task in benchmark["tasks"]
    ]


BINDINGS = {
    "python": Binding(
        package="binding-conversion-python",
        example="spikard_bench_python",
        features=("extension-module",),
        installed_as="spikard_bench_python.abi3.so",
        criterion=python_criterion,
        host=python_host,
        read_host_report=read_junit,
    ),
    "node": Binding(
        package="binding-conversion-node",
        example="spikard_bench_node",
        features=(),
        installed_as="spikard_bench_node.node",
        criterion=node_criterion,
        host=node_host,
        read_host_report=read_vitest,
    ),
}


def find_artifact(messages: Iterable[str], example: str) -> tuple[Path, dict]:
    """Find the library cargo built for the example, and the profile it used."""
    for line in messages:
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") != "compiler-artifact" or message["target"]["name"] != example:
            continue
        for name in message["filenames"]:
            if Path(name).suffix in {".so", ".dylib", ".dll"}:
                return Path(name), message["profile"]
    message = f"cargo built no library {example}"
    raise BenchError(message)


def require_release(profile: Mapping[str, object]) -> None:
    """Refuse a debug build, whose timings say nothing."""
    if profile["debug_assertions"] or profile["opt_level"] == "0":
        message = "the binding was built in debug mode"
        raise BenchError(message)


def build(binding: Binding, profile: str, *, smoke: bool) -> Path:
    """Build the extension and put it where the host can load it."""
    command = ["cargo", "build", "--locked", "--profile", profile, "--message-format=json-render-diagnostics"]
    command += ["--package", binding.package, "--example", binding.example]
    if binding.features:
        command += ["--features", ",".join(binding.features)]
    environment = {**os.environ, "PYO3_PYTHON": sys.executable}
    if smoke:
        # Nothing is timed, and the link-time optimization takes most of the build.
        environment |= {"CARGO_PROFILE_RELEASE_LTO": "off", "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "16"}
    result = subprocess.run(
        command, cwd=REPO_ROOT, env=environment, stdout=subprocess.PIPE, text=True, encoding="utf-8", check=False
    )
    if result.returncode != 0:
        message = "the extension does not build"
        raise BenchError(message)
    library, used_profile = find_artifact(result.stdout.splitlines(), binding.example)
    require_release(used_profile)
    extension = OUTPUT / binding.installed_as
    extension.parent.mkdir(parents=True, exist_ok=True)
    # A process may still have the last build open, and overwriting a mapped library crashes it.
    extension.unlink(missing_ok=True)
    shutil.copyfile(library, extension)
    return extension


def execute(command: Sequence[str], environment: Mapping[str, str]) -> str:
    """Run a command, echo its output as it arrives and return it."""
    lines = []
    with subprocess.Popen(
        command,
        cwd=REPO_ROOT,
        env={**os.environ, **environment},
        stdout=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    ) as process:
        for line in process.stdout or ():
            sys.stdout.write(line)
            sys.stdout.flush()
            lines.append(line)
    if process.returncode != 0:
        message = f"{Path(command[0]).name} exited with status {process.returncode}"
        raise BenchError(message)
    return "".join(lines)


def require_all(tool: str, ran: Sequence[str]) -> None:
    """Fail unless every case ran exactly once on both sides."""
    if sorted(ran) != sorted(EXPECTED):
        message = (
            f"{tool} ran {len(ran)} benches instead of {len(EXPECTED)}; "
            f"missing: {sorted(EXPECTED - set(ran))}, unexpected: {sorted(set(ran) - EXPECTED)}"
        )
        raise BenchError(message)


def without_group(benchmark: str) -> str:
    """Turn criterion's `conversion_python/bridge/<case>` into `bridge/<case>`."""
    return benchmark.partition("/")[2]


def parse_estimates(output: str) -> dict[str, float]:
    """Return criterion's estimates in nanoseconds, by `side/case`."""
    estimates = {}
    previous = ""
    for line in output.splitlines():
        text = line.rstrip()
        if measured := MEASURED.match(text):
            estimates[without_group(measured["id"] or previous)] = float(measured["value"]) * UNITS[measured["unit"]]
        previous = text
    return estimates


def overhead_table(estimates: Mapping[str, float]) -> str:
    """Compare the bridge with the direct call, as Markdown for a pull request."""
    lines = ["| Case | Rust handler (µs) | Through the bridge (µs) | Overhead (µs) | Ratio |"]
    lines.append("| --- | ---: | ---: | ---: | ---: |")
    for case in CASES:
        direct, bridge = (estimates[f"{side}/{case}"] / UNITS["µs"] for side in SIDES)
        lines.append(f"| `{case}` | {direct:.2f} | {bridge:.2f} | {bridge - direct:.2f} | {bridge / direct:.1f} |")
    return "\n".join([*lines, ""])


def run(name: str, *, smoke: bool, profile: str, table: Path | None) -> None:
    """Build the extension and run the benches from both sides."""
    binding = BINDINGS[name]
    extension = build(binding, profile, smoke=smoke)
    report = OUTPUT / f"{name}-report"

    report.unlink(missing_ok=True)
    command, environment = binding.criterion(extension)
    flags = ["--smoke"] if smoke else []
    output = execute([*command, str(report), str(OUTPUT / "criterion"), *flags], environment)
    ran = json.loads(report.read_text(encoding="utf-8"))
    require_all("criterion", [without_group(benchmark) for benchmark in ran])
    if not smoke:
        estimates = parse_estimates(output)
        require_all("criterion", list(estimates))

    report.unlink()
    command, environment = binding.host(extension, report, smoke)
    execute(command, environment)
    require_all("the host", binding.read_host_report(report))

    sys.stdout.write(f"\n{name}: {len(EXPECTED)} criterion benches and {len(EXPECTED)} host benches ran\n")
    if not smoke:
        rendered = overhead_table(estimates)
        sys.stdout.write(f"\n{rendered}")
        if table:
            table.write_text(rendered, encoding="utf-8")


def main() -> int:
    """Run the benches of one binding and return the exit status."""
    parser = argparse.ArgumentParser(description="Benchmark the handler bridge of a binding.")
    parser.add_argument("binding", choices=sorted(BINDINGS))
    parser.add_argument("--smoke", action="store_true", help="call everything once, without timing it")
    parser.add_argument("--table", type=Path, metavar="FILE", help="write the overhead to FILE as Markdown")
    parser.add_argument("--profile", default="release", help="the cargo profile; a debug build is refused")
    arguments = parser.parse_args()
    if arguments.table and arguments.smoke:
        parser.error("--table needs a timed run")
    try:
        run(arguments.binding, smoke=arguments.smoke, profile=arguments.profile, table=arguments.table)
    except (BenchError, OSError) as error:
        sys.stderr.write(f"bench:binding:{arguments.binding}: {error}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
