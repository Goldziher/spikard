#!/usr/bin/env python3
"""Run the criterion micro benchmarks and check that none went missing.

`cargo bench` exits 0 when a filter matches nothing or a group is no longer registered, so the exit
status alone does not show that anything was measured. This script counts the benchmarks that reported
a result. Without a filter every group must hold exactly the number in EXPECTED; with one, at least one
benchmark must have run.

After a timed run it also prints what Spikard and each middleware add to a request, from the `stack` group, and
whether a server with an empty set of hooks is within noise of one without hooks: their confidence intervals overlap.
The verdict is a report and does not change the exit status.

Usage (`mise run bench:micro -- <arguments>` passes them on):
    python3 scripts/bench/run_micro.py [FILTER] [--smoke] [--table FILE] [--no-run]
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Iterable, Mapping, Sequence

REPO_ROOT = Path(__file__).resolve().parents[2]

# Benchmarks per group, the first segment of a benchmark id. Update it with the benches.
EXPECTED: dict[str, int] = {
    "extract": 8,
    "parse": 7,
    "route_matching": 4,
    "router": 15,
    "serialize": 8,
    "stack": 9,
    "validate": 8,
}

CARGO_BENCH = [
    *("cargo", "bench", "--locked"),
    *("-p", "spikard-core", "--bench", "core_hot_paths"),
    *("-p", "spikard-http", "--bench", "http_hot_paths"),
]

# "<id>  time:   [<low> <estimate> <high>]". An id longer than 23 characters is on the line before. The
# comparison with an earlier run has percentages here instead of durations, so it does not match.
DURATION = r"[\d.]+ (?:ps|ns|µs|us|ms|s)"
MEASURED = re.compile(rf"^(?P<id>\S+)?\s+time:\s+\[(?P<low>{DURATION}) (?P<estimate>{DURATION}) (?P<high>{DURATION})\]")
SMOKE_TESTED = re.compile(r"^Testing (?P<id>\S+)$")

NANOSECONDS = {"ps": 0.001, "ns": 1.0, "µs": 1_000.0, "us": 1_000.0, "ms": 1_000_000.0, "s": 1_000_000_000.0}

# The benchmarks that the rest of the `stack` group is compared with.
REFERENCES = {"axum": "stack/axum", "no middleware": "stack/no_middleware"}
# An empty set of hooks and the server without hooks that it has to be within noise of.
UNREGISTERED, NO_HOOKS = "stack/hooks_not_registered", "stack/no_middleware"


@dataclass(frozen=True)
class Result:
    """One benchmark that reported a result; a smoke run has no estimate."""

    benchmark: str
    estimate: str | None
    # The bounds of the confidence interval that criterion prints around the estimate.
    interval: tuple[str, str] | None = field(default=None, compare=False)


def parse_results(lines: Iterable[str]) -> list[Result]:
    """Return the benchmarks that finished, in the order criterion reported them."""
    results = []
    previous = ""
    pending = None
    for line in lines:
        text = line.rstrip()
        if measured := MEASURED.match(text):
            interval = (measured["low"], measured["high"])
            results.append(Result(measured["id"] or previous, measured["estimate"], interval))
        elif tested := SMOKE_TESTED.match(text):
            pending = tested["id"]
        elif text == "Success" and pending is not None:
            results.append(Result(pending, None))
            pending = None
        previous = text
    return results


def find_problems(results: Sequence[Result], expected: Mapping[str, int], *, filtered: bool) -> list[str]:
    """Say what is wrong with the set of benchmarks that ran."""
    if filtered:
        return [] if results else ["the filter matched no benchmark"]
    found = Counter(result.benchmark.split("/", 1)[0] for result in results)
    return [
        f"group '{group}': expected {expected.get(group, 0)} benchmarks, {found[group]} ran"
        for group in sorted({*expected, *found})
        if found[group] != expected.get(group, 0)
    ]


def markdown_table(results: Iterable[Result]) -> str:
    """Render the estimates as a table for a pull request."""
    rows = [f"| `{result.benchmark}` | {result.estimate} |" for result in results]
    return "\n".join(["| Benchmark | Time |", "| --- | ---: |", *rows, ""])


def nanoseconds(estimate: str) -> float:
    """Convert an estimate such as `1.24 µs`."""
    number, unit = estimate.split()
    return float(number) * NANOSECONDS[unit]


def stack_table(results: Iterable[Result]) -> str:
    """Render what each configuration of the `stack` group adds; empty unless both references were timed."""
    times = {
        result.benchmark: nanoseconds(result.estimate)
        for result in results
        if result.benchmark.startswith("stack/") and result.estimate is not None
    }
    if any(reference not in times for reference in REFERENCES.values()):
        return ""
    lines = [
        f"| Configuration | Time | {' | '.join(f'Over {name}' for name in REFERENCES)} |",
        "| --- | ---: |" + " ---: |" * len(REFERENCES),
    ]
    for benchmark, time in times.items():
        added = [f"{time - times[reference]:+,.1f} ns" for reference in REFERENCES.values()]
        lines.append(f"| `{benchmark}` | {time:,.1f} ns | {' | '.join(added)} |")
    return "\n".join([*lines, ""])


def noise_verdict(results: Iterable[Result]) -> str:
    """Say whether unregistered hooks cost more than the noise; empty unless both benchmarks were timed."""
    timed = {result.benchmark: result for result in results if result.estimate is not None}
    unregistered, no_hooks = timed.get(UNREGISTERED), timed.get(NO_HOOKS)
    if unregistered is None or no_hooks is None or unregistered.interval is None or no_hooks.interval is None:
        return ""
    low, high = map(nanoseconds, unregistered.interval)
    reference_low, reference_high = map(nanoseconds, no_hooks.interval)
    added = nanoseconds(unregistered.estimate) - nanoseconds(no_hooks.estimate)
    if low <= reference_high and reference_low <= high:
        verdict = "overlap, so it is within noise"
    else:
        verdict = "do not overlap, so it is not within noise: run again, and file an issue if it stays"
    return (
        f"`{UNREGISTERED}` adds {added:+,.1f} ns to `{NO_HOOKS}`. "
        f"The confidence intervals [{', '.join(unregistered.interval)}] and [{', '.join(no_hooks.interval)}] "
        f"{verdict}.\n"
    )


def run(command: Sequence[str]) -> tuple[int, list[str]]:
    """Run a command, echo its output as it arrives and return it."""
    lines = []
    with subprocess.Popen(command, cwd=REPO_ROOT, stdout=subprocess.PIPE, text=True, encoding="utf-8") as process:
        for line in process.stdout or ():
            sys.stdout.write(line)
            sys.stdout.flush()
            lines.append(line)
    return process.returncode, lines


def main() -> int:
    """Run the benchmarks and return the exit status."""
    parser = argparse.ArgumentParser(description="Run the criterion micro benchmarks.")
    parser.add_argument("filter", nargs="?", help="run only the benchmarks whose id matches this regex")
    parser.add_argument("--smoke", action="store_true", help="run each benchmark once, without timing it")
    parser.add_argument("--table", type=Path, metavar="FILE", help="write the estimates to FILE as Markdown")
    parser.add_argument("--no-run", action="store_true", help="only compile the benchmarks")
    arguments = parser.parse_args()
    if arguments.table and (arguments.smoke or arguments.no_run):
        parser.error("--table needs a timed run")

    if arguments.no_run:
        return run([*CARGO_BENCH, "--no-run"])[0]

    command = [*CARGO_BENCH, "--", "--noplot", "--color", "never"]
    if arguments.smoke:
        command.append("--test")
    if arguments.filter is not None:
        command.append(arguments.filter)
    status, lines = run(command)
    if status != 0:
        return status

    results = parse_results(lines)
    problems = find_problems(results, EXPECTED, filtered=arguments.filter is not None)
    for problem in problems:
        sys.stderr.write(f"bench:micro: {problem}\n")
    if problems:
        return 1

    stack = stack_table(results)
    if verdict := noise_verdict(results):
        stack += f"\n{verdict}"
    if arguments.table:
        tables = [markdown_table(results), *([stack] if stack else [])]
        arguments.table.write_text("\n".join(tables), encoding="utf-8")
    sys.stdout.write(stack)
    sys.stdout.write(f"bench:micro: {len(results)} benchmarks ran\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
