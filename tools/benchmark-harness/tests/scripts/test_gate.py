"""Verify that the instruction gate notices regressions and refuses to pass without a comparison."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import os
import re
import stat
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[4]
SPEC = importlib.util.spec_from_file_location("gate", REPO_ROOT / "tools/benchmark-harness/instructions/gate.py")
assert SPEC is not None and SPEC.loader is not None
gate = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = gate
SPEC.loader.exec_module(gate)

# Reports one executable for each bench target, inside the checkout it runs in.
FAKE_CARGO = """#!/usr/bin/env python3
import json, os, sys
if os.environ["CARGO_PROFILE_BENCH_STRIP"] != "none":
    sys.exit("the measured function has no name")
for target in ("core_hot_paths", "http_hot_paths"):
    print(json.dumps({"reason": "compiler-artifact", "target": {"kind": ["bench"], "name": target},
                      "executable": os.path.join(os.getcwd(), target)}))
"""

# Stands in for callgrind and criterion: the counts of a checkout come from its counts.json.
FAKE_VALGRIND = """#!/usr/bin/env python3
import json, os, pathlib, re, sys
if os.environ.get("SPIKARD_COUNT_INSTRUCTIONS") is None:
    sys.exit("the benches would run for the stopwatch")
out = next(a.split("=", 1)[1] for a in sys.argv if a.startswith("--callgrind-out-file="))
executable = next(pathlib.Path(a) for a in sys.argv if a.endswith("_hot_paths") and "::" not in a and "=" not in a)
wanted = re.compile(sys.argv[-1])
counts = json.loads((executable.parent / "counts.json").read_text())[executable.name]
ran = [(name, count) for name, count in counts.items() if wanted.search(name)]
for number, (name, count) in enumerate(ran, 1):
    print(f"Testing {name}\\nSuccess\\n")
    pathlib.Path(f"{out}.{number}").write_text(f"desc: Trigger: --dump-after=region\\ntotals: {count}\\n")
pathlib.Path(out).write_text("desc: Trigger: Program termination\\ntotals: 0\\n")
"""


def write_executable(path: Path, text: str) -> None:
    """Write a script that can be started by name."""
    path.write_text(text, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class RunGateTests(unittest.TestCase):
    """Run the whole gate with stand-ins for cargo and valgrind."""

    def setUp(self) -> None:
        """Create two checkouts, a configuration and the stand-ins."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        for name in ("bin", "base", "head"):
            (self.root / name).mkdir()
        write_executable(self.root / "bin/cargo", FAKE_CARGO)
        write_executable(self.root / "bin/valgrind", FAKE_VALGRIND)
        self.configure([{"id": "validate/valid"}, {"id": "router/static/100"}])

    def configure(self, benches: list[dict]) -> None:
        """Write the list of gated benches."""
        (self.root / "gate.json").write_text(json.dumps({"threshold": 0.05, "benches": benches}), encoding="utf-8")

    def counts(self, checkout: str, router: dict[str, int], core: dict[str, int] | None = None) -> None:
        """Say what callgrind counts in a checkout."""
        counts = {"core_hot_paths": {"validate/valid": 5_000} if core is None else core, "http_hot_paths": router}
        (self.root / checkout / "counts.json").write_text(json.dumps(counts), encoding="utf-8")

    def run_gate(self, *extra: str) -> tuple[int, str, str]:
        """Run the gate and return its status, output and errors."""
        output, errors = io.StringIO(), io.StringIO()
        path = f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}"
        with (
            mock.patch.object(gate, "REPO_ROOT", self.root / "head"),
            mock.patch.object(gate, "CONFIG", self.root / "gate.json"),
            mock.patch.object(sys, "argv", ["gate.py", "--base", str(self.root / "base"), *extra]),
            mock.patch.dict(os.environ, {"PATH": path}),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(errors),
        ):
            status = gate.main()
        return status, output.getvalue(), errors.getvalue()

    def test_should_pass_equal_checkouts_and_say_how_many_benches_it_compared(self) -> None:
        """Only the gated benches run, and the summary file gets the report."""
        for checkout in ("base", "head"):
            self.counts(checkout, {"router/static/100": 1_000, "router/static/1000": 9_000})
        summary = self.root / "summary.md"
        status, output, errors = self.run_gate("--summary", str(summary))
        assert (status, errors) == (0, "")
        assert "Compared 2 benches, 0 regressed." in output
        assert "router/static/1000" not in output
        assert summary.read_text(encoding="utf-8") == output

    def test_should_fail_a_ten_percent_slowdown_and_name_the_bench(self) -> None:
        """A slower lookup disappears in a whole request, so the bench of the lookup alone has to catch it."""
        self.configure([{"id": "validate/valid"}, {"id": "router/static/100"}, {"id": "route_matching/static/100"}])
        self.counts("base", {"route_matching/static/100": 1_000, "router/static/100": 20_000})
        self.counts("head", {"route_matching/static/100": 1_100, "router/static/100": 20_100})
        status, output, errors = self.run_gate()
        assert status == 1
        assert errors == (
            "instruction gate: route_matching/static/100 executes +10.00% instructions, the limit is +5.0%\n"
        )
        assert "Compared 3 benches, 1 regressed." in output

    def test_should_accept_a_regression_that_the_configuration_allows(self) -> None:
        """A bench may have its own threshold."""
        self.configure([{"id": "validate/valid"}, {"id": "router/static/100", "threshold": 0.12}])
        self.counts("base", {"router/static/100": 1_000})
        self.counts("head", {"router/static/100": 1_100})
        assert self.run_gate()[0] == 0

    def test_should_fail_when_a_gated_bench_does_not_run(self) -> None:
        """A renamed bench must not leave the gate unnoticed."""
        self.counts("base", {"router/static/100": 1_000})
        self.counts("head", {"router/fixed/100": 1_000})
        status, _, errors = self.run_gate()
        assert status == 1
        assert "gated benches that did not run: router/static/100" in errors

    def test_should_fail_when_the_base_has_no_bench(self) -> None:
        """Zero comparisons are a failure."""
        self.counts("base", {}, core={})
        self.counts("head", {"router/static/100": 1_000})
        status, _, errors = self.run_gate()
        assert status == 1
        assert "nothing was compared" in errors

    def test_should_name_a_bench_that_only_the_head_has(self) -> None:
        """A new bench has nothing to be compared with."""
        self.counts("base", {})
        self.counts("head", {"router/static/100": 1_000})
        status, output, _ = self.run_gate()
        assert status == 0
        assert "Only the head has: `router/static/100`." in output
        assert "Compared 1 benches, 0 regressed." in output

    def test_should_fail_when_callgrind_counted_nothing(self) -> None:
        """A binary whose function names were stripped counts zero instructions."""
        for checkout in ("base", "head"):
            self.counts(checkout, {"router/static/100": 0})
        status, _, errors = self.run_gate()
        assert status == 1
        assert "callgrind counted no instruction for router/static/100" in errors

    def test_should_refuse_to_compare_a_checkout_with_itself(self) -> None:
        """That comparison can never fail."""
        self.counts("head", {"router/static/100": 1_000})
        (self.root / "base").rmdir()
        (self.root / "base").symlink_to(self.root / "head")
        status, _, errors = self.run_gate()
        assert status == 1
        assert "--base is this checkout" in errors


class ParsingTests(unittest.TestCase):
    """Check the pieces that read the output of other programs."""

    def test_should_order_regions_by_number_and_skip_the_final_dump(self) -> None:
        """The tenth part comes after the second, and the dump at the exit is not a region."""
        with tempfile.TemporaryDirectory() as directory:
            for number, count in ((1, 11), (2, 22), (10, 100)):
                text = f"part: {number}\ndesc: Trigger: --dump-after=core_hot_paths::counting::measured_region\n"
                (Path(directory) / f"count.{number}").write_text(f"{text}totals: {count}\n", encoding="utf-8")
            final = "desc: Trigger: Program termination\ntotals: 7\n"
            (Path(directory) / "count.11").write_text(final, encoding="utf-8")
            assert gate.region_counts(Path(directory), "count") == [11, 22, 100]

    def test_should_reject_a_bench_without_a_count(self) -> None:
        """Otherwise every later count would belong to the wrong bench."""
        with self.assertRaisesRegex(gate.GateError, "ran 2 benches, but callgrind counted 1"):  # noqa: PT027
            gate.pair_counts(["a", "b"], [1])

    def test_should_leave_out_a_bench_that_did_not_finish(self) -> None:
        """A bench that panicked printed only its first line."""
        assert gate.finished_benches("Testing a/1\nSuccess\n\nTesting a/2\n") == ["a/1"]

    def test_should_reject_a_build_without_a_bench_binary(self) -> None:
        """A renamed bench target must not shrink the comparison."""
        with self.assertRaisesRegex(gate.GateError, "core_hot_paths, http_hot_paths"):  # noqa: PT027
            gate.executables(['{"reason": "build-finished", "success": true}'])

    def test_should_reject_an_empty_or_repeating_list(self) -> None:
        """The configuration cannot disable the gate by being empty."""
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "gate.json"
            for benches, problem in (([], "lists no bench"), ([{"id": "a"}, {"id": "a"}], "twice")):
                path.write_text(json.dumps({"threshold": 0.05, "benches": benches}), encoding="utf-8")
                with self.assertRaisesRegex(gate.GateError, problem):  # noqa: PT027
                    gate.read_thresholds(path)


class RepositoryTests(unittest.TestCase):
    """Keep the names the gate depends on in step with the benches."""

    def test_should_gate_route_matching_at_five_percent(self) -> None:
        """The committed configuration covers every group of benches."""
        thresholds = gate.read_thresholds(gate.CONFIG)
        assert {benchmark.split("/")[0] for benchmark in thresholds} == {
            "extract",
            "parse",
            "route_matching",
            "router",
            "serialize",
            "stack",
            "validate",
        }
        assert set(thresholds.values()) == {0.05}

    def test_should_match_routes_with_the_crate_axum_uses(self) -> None:
        """With two versions of matchit in the build, the bench could measure the one that serves no request."""
        lock = tomllib.loads((REPO_ROOT / "Cargo.lock").read_text(encoding="utf-8"))
        assert [package["name"] for package in lock["package"]].count("matchit") == 1
        axum = next(package for package in lock["package"] if package["name"] == "axum")
        assert "matchit" in axum["dependencies"]

    def test_should_find_the_measured_function_in_every_bench_target(self) -> None:
        """Callgrind gets the path of the function, so a renamed module or function would count nothing."""
        source = (REPO_ROOT / "crates/spikard-core/benches/counting/mod.rs").read_text(encoding="utf-8")
        assert re.search(r"#\[inline\(never\)\]\nfn measured_region\(", source)
        for target, package in gate.TARGETS.items():
            main = (REPO_ROOT / "crates" / package / "benches" / target / "main.rs").read_text(encoding="utf-8")
            assert "\nmod counting;" in main, target


if __name__ == "__main__":
    unittest.main()
