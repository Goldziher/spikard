"""Tests for the Rust coverage report."""

from __future__ import annotations

import contextlib
import io
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import rust_coverage  # noqa: E402
import rust_tests  # noqa: E402
from rust_coverage import CORE_CRATES, EXCLUDED_CRATES  # noqa: E402


def lcov(skip: str | None = None) -> str:
    """A report with two files of 8 covered lines of 10 for each core crate but one."""
    return "".join(
        f"SF:{ROOT / directory}/src/{file}.rs\nDA:1,1\nLF:10\nLH:8\nend_of_record\n"
        for name, directory in CORE_CRATES.items()
        if name != skip
        for file in ("lib", "grpc/mod")
    )


def run_main(report: str | None, status: int = 0, ran: int = 2) -> tuple[int, str, str, str]:
    """Run the script with a cargo that knows 2 tests, runs some, writes a report and exits with a status."""
    with tempfile.TemporaryDirectory() as directory:
        output, summary = Path(directory) / "rust.lcov", Path(directory) / "summary.md"
        junit = Path(directory) / "junit.xml"
        output.write_text(lcov(), encoding="utf-8")

        def cargo(command: list[str], **_: object) -> subprocess.CompletedProcess[str]:
            if command == ["cargo", "nextest", "--version"]:
                return subprocess.CompletedProcess(command, 0)
            assert command[:2] == ["cargo", "llvm-cov"]
            assert [command[i + 1] for i, word in enumerate(command) if word == "--package"] == list(CORE_CRATES)
            assert command[command.index("--features") + 1] == ",".join(rust_coverage.FEATURES)
            if command[2] == "test":
                assert "--no-report" in command, "the coverage report must not be written again"
                return subprocess.CompletedProcess(command, 0, "first: test\nsecond: test\n")
            assert command[2] == "nextest"
            assert command[command.index("--failure-mode") + 1] == "all", "one corrupt profile must not lose the report"
            cases = "".join(f'<testcase name="{name}"/>' for name in ("first", "second")[:ran])
            junit.write_text(f"<testsuites><testsuite>{cases}</testsuite></testsuites>", encoding="utf-8")
            if report is not None:
                output.write_text(report, encoding="utf-8")
            return subprocess.CompletedProcess(command, status)

        out, err = io.StringIO(), io.StringIO()
        with (
            mock.patch.object(rust_tests.subprocess, "run", cargo),
            mock.patch.object(rust_tests, "JUNIT", junit),
            mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary)}),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            result = rust_coverage.main(["rust_coverage.py", str(output)])
        return result, out.getvalue(), err.getvalue(), summary.read_text(encoding="utf-8") if summary.exists() else ""


class RustCoverageTests(unittest.TestCase):
    """Run the script with reports that are complete, partial and missing."""

    def test_reports_each_core_crate_and_the_total(self) -> None:
        """Files of one crate add up, and spikard-http is not counted as spikard."""
        status, output, errors, summary = run_main(lcov())
        assert (status, errors) == (0, "")
        for name in CORE_CRATES:
            assert f"| {name} | 16 | 20 | 80.00% |" in output
        assert f"| Total | {16 * len(CORE_CRATES)} | {20 * len(CORE_CRATES)} | 80.00% |" in summary

    def test_names_each_excluded_crate_with_its_reason(self) -> None:
        """The reader sees what the number leaves out."""
        _, _, _, summary = run_main(lcov())
        assert f"| spikard-py | {rust_coverage.BINDING} |" in summary
        assert f"| spikard-alef | {rust_coverage.TOOL} |" in summary

    def test_fails_when_a_core_crate_is_not_covered(self) -> None:
        """A crate whose tests did not run is an error, not 0%."""
        status, _, errors, _ = run_main(lcov(skip="spikard-http"))
        assert status == 1
        assert "no line of spikard-http was covered" in errors

    def test_fails_when_a_feature_is_not_covered(self) -> None:
        """A build without the feature still covers its crate."""
        report = lcov()
        for change in (
            ("src/grpc/mod.rs", "src/other.rs"),
            ("src/grpc/mod.rs\nDA:1,1\nLF:10\nLH:8", "src/grpc/mod.rs\nLH:0"),
        ):
            with self.subTest(change=change):
                status, _, errors, _ = run_main(report.replace(*change))
                assert status == 1
                assert "no line of the feature spikard/unstable-grpc was covered" in errors

    def test_each_feature_is_in_its_manifest_and_gates_its_directory(self) -> None:
        """A renamed feature or directory cannot leave the list behind."""
        for feature, directory in rust_coverage.FEATURES.items():
            crate, name = feature.split("/")
            manifest = tomllib.loads((ROOT / CORE_CRATES[crate] / "Cargo.toml").read_text(encoding="utf-8"))
            assert name in manifest["features"]
            assert (ROOT / directory).is_dir()

    def test_fails_on_an_empty_and_on_a_missing_report(self) -> None:
        """The report of an earlier run is deleted first."""
        for report in ("", None):
            with self.subTest(report=report):
                assert run_main(report)[0] == 1

    def test_keeps_the_status_of_cargo(self) -> None:
        """A failing test fails the job."""
        assert run_main(lcov(), status=101)[0] == 101

    def test_fails_when_nextest_left_a_test_out(self) -> None:
        """The coverage of the other tests can still look complete."""
        status, _, errors, _ = run_main(lcov(), ran=1)
        assert status == 1
        assert "cargo knows 2 tests and cargo-nextest reported 1" in errors

    def test_fails_on_a_crate_in_neither_list(self) -> None:
        """A new crate must be measured or left out for a stated reason."""
        lines = dict.fromkeys(CORE_CRATES, (1, 1))
        assert rust_coverage.problems([*CORE_CRATES, *EXCLUDED_CRATES], lines) == []
        assert len(rust_coverage.problems(["spikard-new"], lines)) == 1

    def test_the_lists_match_the_repository(self) -> None:
        """Every workspace crate is in exactly one list, and Codecov has a component for each measured one."""
        crates = set(rust_coverage.workspace_crates(ROOT))
        assert len(crates) > len(CORE_CRATES)
        assert crates <= {*CORE_CRATES, *EXCLUDED_CRATES}
        assert set(CORE_CRATES) <= crates
        assert not set(CORE_CRATES) & set(EXCLUDED_CRATES)
        config = yaml.safe_load((ROOT / ".codecov.yml").read_text(encoding="utf-8"))
        components = config["component_management"]["individual_components"]
        assert {item["component_id"]: item["paths"] for item in components} == {
            name: [f"{directory}/**"] for name, directory in CORE_CRATES.items()
        }

    def test_the_uncovered_tests_are_the_rest_of_all_tests(self) -> None:
        """Coverage leaves out the doctests and the crates that are not measured; the second task runs exactly those."""
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        runner, doctest = "python3 scripts/ci/python/rust_tests.py", "cargo test --locked --no-fail-fast --doc"
        everything = tasks["rust:test"]["run"].replace(" --release", "")
        assert f"\n{runner} --workspace {{{{vars.alef_excludes}}}} || status=$?\n" in everything
        assert f"\n{doctest} --workspace {{{{vars.alef_excludes}}}} || status=$?\n" in everything
        assert everything.endswith('\nexit "$status"\n')
        others, doctests = tasks["rust:test:uncovered"]["run"]
        assert others.startswith(f"{runner} --workspace {{{{vars.alef_excludes}}}} --exclude")
        assert re.findall(r"--exclude (\S+)", others) == list(CORE_CRATES)
        features = ",".join(rust_coverage.FEATURES)
        assert doctests == f"{doctest} --workspace {{{{vars.alef_excludes}}}} --features {features}"


if __name__ == "__main__":
    unittest.main()
