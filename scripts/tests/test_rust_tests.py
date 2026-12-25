"""Tests for the script that runs and counts the Rust tests."""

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

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import rust_tests  # noqa: E402

LIST = "auth::denies: test\nauth::allows: test\nauth::allows: test\nslow: test\nencode: benchmark\n"
CASES = """\
<testsuites><testsuite name="spikard">
<testcase name="auth::denies" classname="spikard"/><testcase name="auth::allows" classname="spikard"/>
</testsuite><testsuite name="spikard-http">
<testcase name="auth::allows" classname="spikard-http"/>
<testcase name="slow" classname="spikard-http"><skipped message="ignored"/></testcase>
</testsuite></testsuites>
"""


def cargo_tests(path: Path, source: Path | None = None) -> set[str]:
    """The tests of a file that run cargo on generated Rust code, named as nextest does.

    A unit test has its module path in front, which `source`, the directory of the crate root, makes known.
    """
    runs_cargo = r"QualityValidator::new\(TargetLanguage::Rust\)|_passes\(\s*TargetLanguage::Rust"
    head, *tests = re.split(r"#\[(?:tokio::)?test\b[^\]]*\]", path.read_text(encoding="utf-8"))
    # The helpers stand above the first test, and a test that calls one runs cargo too. ~keep
    functions = re.split(r"\bfn (?=\w+\s*[(<])", head)[1:]
    helpers = [re.match(r"\w+", function)[0] for function in functions if re.search(runs_cargo, function)]
    pattern = re.compile("|".join([runs_cargo, *(rf"\b{helper}\(" for helper in helpers)]))
    modules: list[str] = []
    if source:
        modules = [part for part in path.relative_to(source).with_suffix("").parts if part not in {"mod", "lib"}]
        modules += re.findall(r"^mod (\w+) \{", head, re.MULTILINE)
    return {"::".join([*modules, re.search(r"fn (\w+)", test)[1]]) for test in tests if pattern.search(test)}


class RustTestsTests(unittest.TestCase):
    """Run the script with cargo itself replaced."""

    def setUp(self) -> None:
        """Start with the report of an earlier, complete run."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.junit, self.summary = Path(directory.name) / "junit.xml", Path(directory.name) / "summary.md"
        self.junit.write_text(CASES, encoding="utf-8")
        self.commands: list[list[str]] = []

    def run_main(
        self, report: str | None = CASES, listing: str = LIST, statuses: tuple[int, int, int] = (0, 0, 0)
    ) -> tuple[int, str, str]:
        """Run the script; the statuses are those of the version, the run and the list."""

        def cargo(command: list[str], **_: object) -> subprocess.CompletedProcess[str]:
            self.commands.append(command)
            if command == ["cargo", "nextest", "--version"]:
                return subprocess.CompletedProcess(command, statuses[0])
            if command[:3] == ["cargo", "nextest", "run"]:
                if report is not None:
                    self.junit.write_text(report, encoding="utf-8")
                return subprocess.CompletedProcess(command, statuses[1])
            assert command[:2] == ["cargo", "test"]
            assert command[-4:] == ["--", "--list", "--format", "terse"]
            return subprocess.CompletedProcess(command, statuses[2], listing)

        out, err = io.StringIO(), io.StringIO()
        with (
            mock.patch.object(rust_tests.subprocess, "run", cargo),
            mock.patch.object(rust_tests, "JUNIT", self.junit),
            mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(self.summary)}),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            status = rust_tests.main(["rust_tests.py", "--workspace", "--release"])
        return status, out.getvalue(), err.getvalue()

    def test_a_complete_run_prints_the_count(self) -> None:
        """An ignored test counts, a benchmark does not, and both commands select the same packages."""
        status, output, errors = self.run_main()
        assert (status, errors) == (0, "")
        expected = "Rust tests: cargo-nextest reported all 4 tests that cargo knows, 1 of them ignored"
        assert output.strip() == self.summary.read_text(encoding="utf-8").strip() == expected
        assert all(command[-2:] == ["--workspace", "--release"] for command in self.commands[1:2])
        assert self.commands[2][-6:-4] == ["--workspace", "--release"]

    def test_a_test_that_did_not_run_fails(self) -> None:
        """Two crates can have a test of the same name, so each is counted."""
        report = CASES.replace('<testcase name="auth::allows" classname="spikard-http"/>', "")
        status, _, errors = self.run_main(report)
        assert status == 1
        assert "cargo knows 4 tests and cargo-nextest reported 3" in errors
        assert "missing: auth::allows" in errors

    def test_the_same_number_of_other_tests_fails(self) -> None:
        """The names are compared, not only the count."""
        status, _, errors = self.run_main(CASES.replace("auth::denies", "auth::other"))
        assert status == 1
        assert "missing: auth::denies" in errors
        assert "unknown to cargo: auth::other" in errors

    def test_no_test_and_no_usable_report_fail(self) -> None:
        """The report of the earlier run is deleted first."""
        for report, listing in ((None, LIST), ("", LIST), ("<testsuites/>", ""), ("<testsuites/>", LIST)):
            with self.subTest(report=report, listing=listing):
                assert self.run_main(report, listing)[0] == 1

    def test_the_status_of_a_failure_is_kept(self) -> None:
        """A failing test, and a list that cargo could not make."""
        assert self.run_main(statuses=(0, 100, 0))[0] == 100
        assert self.run_main(statuses=(0, 0, 101))[0] == 1

    def test_a_missing_nextest_names_the_task_that_installs_it(self) -> None:
        """Cargo alone says only that it has no such command."""
        status, _, errors = self.run_main(statuses=(101, 0, 0))
        assert status == 1
        task = re.findall(r"mise run (\S+)`", errors)
        assert task == ["rust:nextest:install"]
        assert task[0] in tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]


class NextestConfigTests(unittest.TestCase):
    """The settings the script and the tests of spikard-cli rely on."""

    def setUp(self) -> None:
        """Read the file."""
        self.config = tomllib.loads((ROOT / ".config/nextest.toml").read_text(encoding="utf-8"))

    def test_the_report_holds_ignored_tests_and_nothing_is_filtered(self) -> None:
        """A default filter or a retry would hide a test from the default run."""
        profile = self.config["profile"]["default"]
        assert profile.keys() == {"junit", "overrides"}
        assert profile["junit"] == {"path": rust_tests.JUNIT.name, "report-skipped": "ignored"}
        assert "store" not in self.config, "JUNIT is below the default store"

    def test_tests_that_run_cargo_share_one_group(self) -> None:
        """Their locks do not reach across the processes of nextest."""
        (override,) = self.config["profile"]["default"]["overrides"]
        assert self.config["test-groups"][override["test-group"]] == {"max-threads": 1}
        crate = ROOT / "crates/spikard-cli"
        unit = {name for path in crate.glob("src/**/*.rs") for name in cargo_tests(path, crate / "src")}
        integration = {name for path in crate.glob("tests/*.rs") for name in cargo_tests(path)}
        assert unit
        assert integration
        assert set(re.findall(r"test\(=([\w:]+)\)", override["filter"])) == unit | integration


if __name__ == "__main__":
    unittest.main()
