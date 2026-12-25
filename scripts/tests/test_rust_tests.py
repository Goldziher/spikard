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


FUNCTION = re.compile(
    r"^(?P<attributes>(?:[ \t]*#\[.*\]\n)*)[ \t]*(?:pub(?:\([^)]*\))? )?(?:async )?fn (?P<name>\w+)", re.MULTILINE
)


def cargo_tests(path: Path, source: Path | None = None) -> set[str]:
    """The tests of a file that run cargo on generated Rust code, named as nextest does.

    A unit test has its module path in front, which `source`, the directory of the crate root, makes known.
    """
    # The generated code and the tests for it stand in raw strings, with functions of their own. ~keep
    text = re.sub(r'\br(#+)".*?"\1', "", path.read_text(encoding="utf-8"), flags=re.DOTALL)
    found = list(FUNCTION.finditer(text))
    ends = [*(match.start() for match in found), len(text)][1:]
    bodies = {match["name"]: text[match.end() : end] for match, end in zip(found, ends, strict=False)}
    for name, body in bodies.items():
        for variable, language in re.findall(r"let (\w+) = (TargetLanguage::\w+);", body):
            bodies[name] = re.sub(rf"\b{variable}\b", language, bodies[name])
    # A helper validates Rust whoever calls it, or the language that its caller names. ~keep
    rust: set[str] = set()
    any_language = {"QualityValidator::new"}
    while True:
        known = len(rust) + len(any_language)
        by_language = rf"\b(?:{'|'.join(any_language)})\(\s*"
        always = re.compile("|".join([rf"{by_language}TargetLanguage::Rust\b", *(rf"\b{name}\(" for name in rust)]))
        rust |= {name for name, body in bodies.items() if always.search(body)}
        any_language |= {name for name, body in bodies.items() if re.search(rf"{by_language}[a-z]", body)}
        if len(rust) + len(any_language) == known:
            break
    modules: list[str] = []
    if source:
        modules = [part for part in path.relative_to(source).with_suffix("").parts if part not in {"mod", "lib"}]
        modules += re.findall(r"^mod (\w+) \{", text, re.MULTILINE)
    tests = {match["name"] for match in found if re.search(r"\btest\b", match["attributes"])}
    return {"::".join([*modules, name]) for name in tests & (rust | any_language)}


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


CARGO_TESTS = """\
fn check(language: TargetLanguage) {
    QualityValidator::new(language).validate_all("");
}

#[test]
fn a_named_language() {
    check(
        TargetLanguage::Rust,
    );
}

#[test]
fn another_language() {
    check(TargetLanguage::Ruby);
}

#[test]
fn another_language_in_a_variable() {
    let language = TargetLanguage::Python;
    check(language);
}

#[test]
#[ignore = "slow"]
fn every_language() {
    for language in LANGUAGES {
        check(language);
    }
}

#[tokio::test]
async fn through_a_later_helper() {
    helper();
}

fn helper() {
    QualityValidator::new(TargetLanguage::Rust).validate_all(r##"
#[test]
fn in_generated_code() {}
"##);
}
"""


class CargoTestsTests(unittest.TestCase):
    """Find the tests that run cargo in the text of a file."""

    def test_helpers_are_followed_and_raw_strings_are_not_read(self) -> None:
        """A unit test carries its module path."""
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            (source / "engine").mkdir()
            integration, unit = source / "engine.rs", source / "engine/mod.rs"
            integration.write_text(CARGO_TESTS, encoding="utf-8")
            unit.write_text(f"mod tests {{\n{CARGO_TESTS}}}\n", encoding="utf-8")
            expected = {"a_named_language", "every_language", "through_a_later_helper"}
            assert cargo_tests(integration) == expected
            assert cargo_tests(unit, source) == {f"engine::tests::{name}" for name in expected}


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
