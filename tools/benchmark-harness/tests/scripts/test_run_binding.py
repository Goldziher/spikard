"""Verify that the binding bench runner refuses debug builds and notices benches that did not run."""

from __future__ import annotations

import importlib.util
import json
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

REPO_ROOT = Path(__file__).resolve().parents[4]
SPEC = importlib.util.spec_from_file_location("run_binding", REPO_ROOT / "tools/benchmark-harness/bindings/run.py")
assert SPEC is not None and SPEC.loader is not None
runner = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = runner
SPEC.loader.exec_module(runner)

RELEASE = {"opt_level": "3", "debug_assertions": False}
DEBUG = {"opt_level": "0", "debug_assertions": True}

# The layout criterion 0.8 prints, with a comparison to an earlier run, which is not a result.
TIMED_OUTPUT = """
conversion_node/direct/1kb_5_headers
                        time:   [900.00 ns 1.5000 µs 1.6000 µs]
                        change: [-1.2345% +0.1000% +1.2000%] (p = 0.51 > 0.05)
conversion_node/bridge/1kb_5_headers
                        time:   [1.9000 ms 2.0000 ms 2.1000 ms]
                 change:
                        time:   [-1.0000% +0.5000% +2.0000%] (p = 0.40 > 0.05)
"""


def artifact(name: str, profile: dict, filenames: list[str]) -> str:
    """Return a message of `cargo build --message-format=json`."""
    return json.dumps(
        {"reason": "compiler-artifact", "target": {"name": name}, "profile": profile, "filenames": filenames}
    )


class BuildTests(unittest.TestCase):
    """Check what the runner accepts from cargo."""

    def test_should_find_the_library_of_the_example(self) -> None:
        """Other artifacts and lines that are not JSON are skipped."""
        messages = ["warning", artifact("other", RELEASE, ["/t/libother.so"]), '{"reason": "build-finished"}']
        messages.append(artifact("wanted", RELEASE, ["/t/libwanted.d", "/t/libwanted.so"]))
        assert runner.find_artifact(messages, "wanted") == (Path("/t/libwanted.so"), RELEASE)

    def test_should_fail_without_a_library(self) -> None:
        """A build that produced nothing must not reuse an old extension."""
        with self.assertRaisesRegex(runner.BenchError, "no library wanted"):  # noqa: PT027
            runner.find_artifact([artifact("wanted", RELEASE, ["/t/libwanted.rlib"])], "wanted")

    def test_should_refuse_a_debug_build(self) -> None:
        """Unoptimized code and debug assertions are both reasons."""
        runner.require_release(RELEASE)
        for profile in (DEBUG, {**RELEASE, "debug_assertions": True}, {**RELEASE, "opt_level": "0"}):
            with self.assertRaisesRegex(runner.BenchError, "debug mode"):  # noqa: PT027
                runner.require_release(profile)

    def test_should_not_install_a_debug_build(self) -> None:
        """The whole build step stops, whichever profile was asked for."""
        completed = mock.Mock(returncode=0, stdout=artifact("spikard_bench_python", DEBUG, ["/t/lib.so"]))
        with (
            mock.patch.object(runner.subprocess, "run", return_value=completed),
            mock.patch.object(runner.shutil, "copyfile") as copy,
            self.assertRaisesRegex(runner.BenchError, "debug mode"),  # noqa: PT027
        ):
            runner.build(runner.BINDINGS["python"], "dev", smoke=False)
        copy.assert_not_called()


class ReportTests(unittest.TestCase):
    """Check the counts and the parsing of the reports."""

    def write(self, text: str) -> Path:
        """Write a report into a temporary directory."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        path = Path(directory.name) / "report"
        path.write_text(text, encoding="utf-8")
        return path

    def test_should_require_every_case_on_both_sides_once(self) -> None:
        """A missing, repeated or unknown bench fails."""
        everything = sorted(runner.EXPECTED)
        runner.require_all("criterion", everything)
        for ran in ([], everything[1:], [*everything, everything[0]], [*everything[1:], "bridge/2kb"]):
            with self.assertRaisesRegex(runner.BenchError, f"ran {len(ran)} benches instead of 8"):  # noqa: PT027
                runner.require_all("criterion", ran)

    def test_should_read_only_passed_tests_from_pytest(self) -> None:
        """A skipped bench did not run. The order of the parameters does not matter."""
        report = self.write(
            '<testsuites><testsuite><testcase name="test_conversion[1kb_5_headers-bridge]"/>'
            '<testcase name="test_conversion[direct-1kb_5_headers]"><properties/></testcase>'
            '<testcase name="test_conversion[direct-1kb_50_headers]"><skipped/></testcase></testsuite></testsuites>'
        )
        assert runner.read_junit(report) == ["bridge/1kb_5_headers", "direct/1kb_5_headers"]

    def test_should_read_only_completed_benches_from_vitest(self) -> None:
        """Vitest lists the benches of a test under it."""
        benchmarks = [{"name": "conversion", "tasks": [{"name": "direct"}, {"name": "bridge"}]}]
        tests = [
            {"title": "1kb_5_headers", "status": "passed", "benchmarks": benchmarks},
            {"title": "1kb_50_headers", "status": "failed", "benchmarks": []},
        ]
        report = self.write(json.dumps({"testResults": [{"assertionResults": tests}]}))
        assert runner.read_vitest(report) == ["direct/1kb_5_headers", "bridge/1kb_5_headers"]

    def test_should_convert_estimates_to_nanoseconds(self) -> None:
        """The middle number is the estimate, whatever its unit."""
        assert runner.parse_estimates(TIMED_OUTPUT) == {"direct/1kb_5_headers": 1_500.0, "bridge/1kb_5_headers": 2e6}

    def test_should_report_the_overhead_of_the_bridge(self) -> None:
        """The table has a row for each case, in microseconds."""
        estimates = {name: 2_000.0 if name.startswith("direct") else 9_000.0 for name in runner.EXPECTED}
        rows = runner.overhead_table(estimates).splitlines()
        assert len(rows) == 2 + len(runner.CASES)
        assert rows[2] == "| `1kb_5_headers` | 2.00 | 9.00 | 7.00 | 4.5 |"


class RepositoryTests(unittest.TestCase):
    """Keep the runner in step with the crates."""

    def test_should_expect_the_cases_the_crate_defines(self) -> None:
        """The runner counts by name, so the names must match."""
        source = (REPO_ROOT / "tools/benchmark-harness/bindings/conversion/src/lib.rs").read_text(encoding="utf-8")
        cases = re.findall(r"Case::new\((\d+), (\d+)\)", source)
        assert [f"{size}kb_{headers}_headers" for size, headers in cases] == list(runner.CASES)

    def test_should_declare_the_dependencies_of_the_generated_crates(self) -> None:
        """The bench crates compile the generated sources, so they need the same dependencies."""
        for bench, generated in (("python", "spikard-py"), ("node", "spikard-node")):
            manifest = REPO_ROOT / "tools/benchmark-harness/bindings" / bench / "Cargo.toml"
            ours = tomllib.loads(manifest.read_text(encoding="utf-8"))["dependencies"]
            source = REPO_ROOT / "crates" / generated / "Cargo.toml"
            theirs = tomllib.loads(source.read_text(encoding="utf-8"))["dependencies"]
            assert theirs.keys() == ours.keys() - {"binding-conversion"}
            for name, dependency in theirs.items():
                if "path" not in dependency:
                    assert ours[name] == dependency, f"{bench}: {name}"


if __name__ == "__main__":
    unittest.main()
