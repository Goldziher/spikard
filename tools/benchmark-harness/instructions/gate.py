#!/usr/bin/env python3
"""Compare the instructions the gated benches execute with those of another checkout.

Both checkouts are built and counted here, one after the other, so the compiler, the C library and the
processor are the same on both sides, and no baseline has to be stored. Each bench runs under callgrind,
which counts only the inside of `counting::measured_region` (crates/spikard-core/benches/counting).

`gate.json` lists the gated benches and the threshold. A bench may have its own `threshold`: raising it in a
pull request is how an accepted regression is recorded.

The gate fails when a bench executes more instructions than its threshold allows, when a gated bench does
not run in this checkout, and when nothing was compared. A bench that only this checkout has is named and
not compared. A count that fell by more than the threshold is reported and does not fail.

Usage:
    python3 tools/benchmark-harness/instructions/gate.py --base DIRECTORY [--summary FILE]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Iterable, Mapping, Sequence

REPO_ROOT = Path(__file__).resolve().parents[3]
CONFIG = Path(__file__).with_name("gate.json")

# Bench target -> package. The target is also the crate name in the name of the measured function.
TARGETS = {"core_hot_paths": "spikard-core", "http_hot_paths": "spikard-http"}

# Hash maps have random seeds, so two counts of one program differ slightly. The median of three is compared.
RUNS = 3

SMOKE_TESTED = re.compile(r"^Testing (?P<id>\S+)$")
REGION_TRIGGER = re.compile(r"^desc: Trigger: --dump-after=", re.MULTILINE)
TOTAL = re.compile(r"^totals: (?P<count>\d+)$", re.MULTILINE)


class GateError(Exception):
    """The gate could not measure what it has to compare."""


@dataclass(frozen=True)
class Comparison:
    """One bench on both sides."""

    benchmark: str
    base: int
    head: int
    threshold: float

    @property
    def change(self) -> float:
        """The relative change, positive when the head executes more instructions."""
        return self.head / self.base - 1

    @property
    def verdict(self) -> str:
        """What the change means for the gate."""
        if self.change > self.threshold:
            return "regression"
        return "improvement" if self.change < -self.threshold else "ok"


def read_thresholds(path: Path) -> dict[str, float]:
    """Return the threshold of every gated bench."""
    config = json.loads(path.read_text(encoding="utf-8"))
    thresholds: dict[str, float] = {}
    for bench in config["benches"]:
        if bench["id"] in thresholds:
            message = f"{path.name} lists {bench['id']} twice"
            raise GateError(message)
        thresholds[bench["id"]] = float(bench.get("threshold", config["threshold"]))
    if not thresholds:
        message = f"{path.name} lists no bench"
        raise GateError(message)
    return thresholds


def executables(messages: Iterable[str]) -> dict[str, Path]:
    """Find the bench binaries in the JSON messages of `cargo bench --no-run`."""
    found = {}
    for line in messages:
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        if "bench" in message["target"]["kind"] and message["target"]["name"] in TARGETS:
            found[message["target"]["name"]] = Path(message["executable"])
    if missing := sorted(TARGETS.keys() - found.keys()):
        message = f"cargo built no bench {', '.join(missing)}"
        raise GateError(message)
    return found


def build(checkout: Path) -> dict[str, Path]:
    """Build the benches of a checkout in its own target directory."""
    command = ["cargo", "bench", "--locked", "--no-run", "--message-format=json-render-diagnostics"]
    for target, package in TARGETS.items():
        command += ["-p", package, "--bench", target]
    # Callgrind finds the measured function by its name, which the release profile strips.
    environment = {**os.environ, "CARGO_PROFILE_BENCH_STRIP": "none"}
    environment.pop("CARGO_TARGET_DIR", None)
    result = subprocess.run(
        command, cwd=checkout, env=environment, stdout=subprocess.PIPE, text=True, encoding="utf-8", check=False
    )
    if result.returncode != 0:
        message = f"the benches of {checkout} do not build"
        raise GateError(message)
    return executables(result.stdout.splitlines())


def finished_benches(output: str) -> list[str]:
    """Return the ids criterion ran, in order. One that started without finishing is left out."""
    finished = []
    pending = None
    for line in output.splitlines():
        if tested := SMOKE_TESTED.match(line):
            pending = tested["id"]
        elif line == "Success" and pending is not None:
            finished.append(pending)
            pending = None
    return finished


def region_counts(directory: Path, name: str) -> list[int]:
    """Return the instructions of each measured region, in the order the regions ran."""
    parts = []
    for path in directory.glob(f"{name}.*"):
        text = path.read_text(encoding="utf-8", errors="replace")
        total = TOTAL.search(text)
        if REGION_TRIGGER.search(text) and total is not None:
            parts.append((int(path.suffix[1:]), int(total["count"])))
    return [count for _, count in sorted(parts)]


def pair_counts(benches: Sequence[str], counts: Sequence[int]) -> dict[str, int]:
    """Assign each count to its bench, which is safe only if there is exactly one for each."""
    if len(benches) != len(counts):
        message = f"criterion ran {len(benches)} benches, but callgrind counted {len(counts)} regions"
        raise GateError(message)
    paired = dict(zip(benches, counts, strict=True))
    if len(paired) != len(benches):
        message = "criterion ran a bench twice"
        raise GateError(message)
    if empty := [benchmark for benchmark, count in paired.items() if count == 0]:
        message = f"callgrind counted no instruction for {', '.join(empty)}"
        raise GateError(message)
    return paired


def count_once(executable: Path, target: str, benches: Iterable[str]) -> dict[str, int]:
    """Run the gated benches of one binary under callgrind."""
    region = f"{target}::counting::measured_region"
    with tempfile.TemporaryDirectory() as directory:
        command = [
            "valgrind",
            "--tool=callgrind",
            f"--toggle-collect={region}",
            f"--dump-after={region}",
            f"--callgrind-out-file={directory}/count",
            str(executable),
            *("--bench", "--test", "--noplot", "--color", "never"),
            f"^({'|'.join(re.escape(benchmark) for benchmark in benches)})$",
        ]
        result = subprocess.run(
            command,
            cwd=directory,
            env={**os.environ, "SPIKARD_COUNT_INSTRUCTIONS": "1"},
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        if result.returncode != 0:
            message = f"{executable} failed under callgrind:\n{result.stdout}{result.stderr}"
            raise GateError(message)
        return pair_counts(finished_benches(result.stdout), region_counts(Path(directory), "count"))


def measure(checkout: Path, benches: Iterable[str]) -> dict[str, int]:
    """Build a checkout and return the median count of each gated bench it has."""
    benches = list(benches)
    medians: dict[str, int] = {}
    for target, executable in build(checkout).items():
        runs = [count_once(executable, target, benches) for _ in range(RUNS)]
        for benchmark in runs[0]:
            if benchmark in medians:
                message = f"two bench targets have a bench {benchmark}"
                raise GateError(message)
            medians[benchmark] = round(statistics.median(run[benchmark] for run in runs))
    return medians


def compare(thresholds: Mapping[str, float], base: Mapping[str, int], head: Mapping[str, int]) -> list[Comparison]:
    """Pair the counts of both sides, in the order of the configuration."""
    for side, counts in (("base", base), ("head", head)):
        if not counts:
            message = f"no gated bench ran on the {side} side, so nothing was compared"
            raise GateError(message)
    if missing := [benchmark for benchmark in thresholds if benchmark not in head]:
        message = f"gated benches that did not run: {', '.join(missing)}"
        raise GateError(message)
    comparisons = [
        Comparison(benchmark, base[benchmark], head[benchmark], threshold)
        for benchmark, threshold in thresholds.items()
        if benchmark in base
    ]
    if not comparisons:
        message = "the two sides have no gated bench in common, so nothing was compared"
        raise GateError(message)
    return comparisons


def report(comparisons: Sequence[Comparison], added: Sequence[str]) -> str:
    """Render the result as Markdown, for the job summary and the log."""
    lines = [
        "| Bench | Base | Head | Change | Allowed | Verdict |",
        "| --- | ---: | ---: | ---: | ---: | --- |",
        *(
            f"| `{item.benchmark}` | {item.base:,} | {item.head:,} | {item.change:+.2%} "
            f"| +{item.threshold:.1%} | {item.verdict} |"
            for item in comparisons
        ),
        "",
    ]
    if added:
        lines += [f"Only the head has: {', '.join(f'`{benchmark}`' for benchmark in added)}.", ""]
    regressions = sum(item.verdict == "regression" for item in comparisons)
    lines += [f"Compared {len(comparisons)} benches, {regressions} regressed.", ""]
    return "\n".join(lines)


def main() -> int:
    """Measure both checkouts and return the exit status."""
    parser = argparse.ArgumentParser(description="Gate instruction counts against another checkout.")
    parser.add_argument("--base", type=Path, required=True, metavar="DIRECTORY", help="the checkout to compare with")
    parser.add_argument("--summary", type=Path, metavar="FILE", help="append the report to FILE")
    arguments = parser.parse_args()

    try:
        base_root = arguments.base.resolve(strict=True)
        if base_root == REPO_ROOT:
            message = "--base is this checkout; pass another one"
            raise GateError(message)
        thresholds = read_thresholds(CONFIG)
        head = measure(REPO_ROOT, thresholds)
        base = measure(base_root, thresholds)
        comparisons = compare(thresholds, base, head)
    except (GateError, OSError) as error:
        sys.stderr.write(f"instruction gate: {error}\n")
        return 1

    text = report(comparisons, [benchmark for benchmark in thresholds if benchmark not in base])
    sys.stdout.write(text)
    if arguments.summary:
        with arguments.summary.open("a", encoding="utf-8") as summary:
            summary.write(text)

    regressions = [item for item in comparisons if item.verdict == "regression"]
    for item in regressions:
        sys.stderr.write(
            f"instruction gate: {item.benchmark} executes {item.change:+.2%} instructions, "
            f"the limit is +{item.threshold:.1%}\n"
        )
    return 1 if regressions else 0


if __name__ == "__main__":
    raise SystemExit(main())
