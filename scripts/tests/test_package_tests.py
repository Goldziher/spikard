"""Tests for the script that runs the package tests of a binding, and for the CI legs that use it."""

from __future__ import annotations

import contextlib
import io
import json
import os
import re
import sys
import tempfile
import unittest
from collections.abc import Iterator
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "scripts/ci/python"), str(ROOT / "scripts/ci/release")]

import package_tests  # noqa: E402
import platforms  # noqa: E402
from package_tests import SUITES, Counts  # noqa: E402

WORKFLOW = ".github/workflows/ci-bindings.yaml"
# ~keep The C ABI is Tier 2, but no leg of this workflow counts tests for it. ci-rust.yaml tests the CLI.
NOT_A_PACKAGE = {"c-ffi", "cli"}

JUNIT = """<testsuites><testsuite name="s"><testsuite name="nested">
<testcase name="a"/><testcase name="b"><skipped/></testcase><testcase name="c"><failure/></testcase>
</testsuite></testsuite></testsuites>"""
JUNIT_EMPTY = '<testsuites><testsuite name="s" tests="0"/></testsuites>'
JUNIT_SKIPPED = '<testsuites><testsuite name="s"><testcase name="b"><skipped/></testcase></testsuite></testsuites>'
TRX = """<TestRun xmlns="http://microsoft.com/schemas/VisualStudio/TeamTest/2010"><Results>
<UnitTestResult outcome="Passed"/><UnitTestResult outcome="NotExecuted"/><UnitTestResult outcome="Failed"/>
</Results></TestRun>"""
TRX_EMPTY = '<TestRun xmlns="http://microsoft.com/schemas/VisualStudio/TeamTest/2010"><Results/></TestRun>'
GO = """=== RUN   TestApp
=== RUN   TestApp/get
--- PASS: TestApp (0.01s)
    --- PASS: TestApp/get (0.00s)
--- SKIP: TestLater (0.00s)
--- FAIL: TestBroken (0.00s)
"""
# What each runner prints or writes when it finds no test and exits 0. ~keep
SILENT = {
    "python": ("no tests ran in 0.01s", None),
    "node": ('None of the selected packages has a "test" script', None),
    "ruby": ("No examples found.", ("rspec.json", '{"summary": {"example_count": 0, "pending_count": 0}}')),
    "php": ("No tests executed!", ("php.xml", JUNIT_EMPTY)),
    "elixir": ("There are no tests to run", None),
    "go": ("?   \tgithub.com/Goldziher/spikard/packages/go\t[no test files]", None),
    "java": ("[INFO] No tests to run.", None),
    "kotlin": ("> Task :test NO-SOURCE", None),
    "csharp": ("No test is available in Spikard.Tests.dll.", ("run.trx", TRX_EMPTY)),
}
PASSING = {
    "python": ("", ("python.xml", JUNIT)),
    "node": ("", ("node.xml", JUNIT)),
    "ruby": ("", ("rspec.json", '{"summary": {"example_count": 3, "pending_count": 1}}')),
    "php": ("", ("php.xml", JUNIT)),
    "elixir": ("3 tests, 0 failures, 1 skipped", None),
    "go": (GO, None),
    "java": ("", ("TEST-a.xml", JUNIT)),
    "kotlin": ("", ("TEST-a.xml", JUNIT)),
    "csharp": ("", ("run.trx", TRX)),
}


@contextlib.contextmanager
def sandbox() -> Iterator[Path]:
    """An empty checkout with a directory for each package."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        for suite in SUITES.values():
            (root / suite.directory).mkdir(parents=True, exist_ok=True)
        yield root


def run_with(
    language: str, runner: tuple[str, tuple[str, str] | None], *, status: int = 0, stale: str | None = None
) -> tuple[int, str, str]:
    """Run a suite whose runner prints a text, writes a report and exits with a status."""
    suite = SUITES[language]
    output, report = runner

    def command(reports: Path) -> list[str]:
        lines = ["import pathlib, sys", f"print({output!r})"]
        if report:
            name, content = report
            target = reports / name
            lines.append(f"pathlib.Path({str(target)!r}).write_text({content!r}, encoding='utf-8')")
        return [sys.executable, "-c", "\n".join([*lines, f"sys.exit({status})"])]

    with sandbox() as root:
        if suite.reports:
            (root / suite.reports).mkdir(parents=True)
            if stale:
                (root / suite.reports / "TEST-old.xml").write_text(stale, encoding="utf-8")
        fake = package_tests.Suite(suite.directory, command, suite.read, suite.reports)
        original = package_tests.run_suite
        out, err = io.StringIO(), io.StringIO()
        with (
            mock.patch.object(package_tests, "run_suite", lambda chosen: original(chosen, root)),
            mock.patch.dict(SUITES, {language: fake}),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            return package_tests.main(["package_tests.py", language]), out.getvalue(), err.getvalue()


class PackageTestsTests(unittest.TestCase):
    """Give every suite the output of a runner that found tests, and of one that found none."""

    def test_a_runner_that_finds_no_test_and_exits_0_fails(self) -> None:
        """This is the false pass the script exists for."""
        assert set(SILENT) == set(SUITES)
        for language, runner in SILENT.items():
            with self.subTest(language=language):
                status, output, errors = run_with(language, runner)
                assert status == 1
                assert f"{language}: 0 package tests collected, 0 skipped, 0 ran" in output
                assert f"{language}: no package test ran" in errors

    def test_the_count_is_printed_and_tests_that_ran_pass(self) -> None:
        """A report with a test that ran passes, whatever the format."""
        assert set(PASSING) == set(SUITES)
        for language, runner in PASSING.items():
            with self.subTest(language=language):
                status, output, _ = run_with(language, runner)
                assert status == 0
                assert f"{language}: 3 package tests collected, 1 skipped, 2 ran" in output

    def test_a_failing_runner_keeps_its_status(self) -> None:
        """A failure is not hidden by a count."""
        assert run_with("go", (GO, None), status=3)[0] == 3

    def test_a_suite_that_skips_every_test_fails(self) -> None:
        """Skipped tests examined nothing."""
        status, output, _ = run_with("python", ("", ("python.xml", JUNIT_SKIPPED)))
        assert status == 1
        assert "1 package tests collected, 1 skipped, 0 ran" in output

    def test_a_report_of_an_earlier_run_does_not_count(self) -> None:
        """Maven and Gradle leave their reports in the build directory."""
        for language in ("java", "kotlin"):
            with self.subTest(language=language):
                assert run_with(language, SILENT[language], stale=JUNIT)[0] == 1

    def test_a_missing_runner_fails(self) -> None:
        """A toolchain that is not installed is an error, not a skip."""
        fake = package_tests.Suite(".", lambda _: ["spikard-no-such-runner"], package_tests.read_go)
        with mock.patch.dict(SUITES, {"go": fake}), contextlib.redirect_stderr(io.StringIO()):
            assert package_tests.main(["package_tests.py", "go"]) == package_tests.TOOL_MISSING

    def test_an_unknown_language_fails(self) -> None:
        """A typing error in a matrix must not pass."""
        for arguments in ([], ["cobol"]):
            with self.subTest(arguments=arguments), contextlib.redirect_stderr(io.StringIO()):
                assert package_tests.main(["package_tests.py", *arguments]) == 2

    def test_csharp_needs_one_test_project(self) -> None:
        """`dotnet test` without a test project would build the library and pass."""
        with sandbox() as root:
            package = root / "packages/csharp"
            with contextlib.suppress(package_tests.CountError):
                package_tests.one_file(package, "*Tests.csproj")
                raise AssertionError("a package without a test project was accepted")
            project = package / "Spikard.Tests/Spikard.Tests.csproj"
            project.parent.mkdir()
            project.touch()
            assert package_tests.one_file(package, "*Tests.csproj") == project

    def test_exunit_summaries(self) -> None:
        """Doctests and properties count; excluded and invalid tests did not run."""
        summaries = {
            "1 doctest, 9 tests, 0 failures": Counts(10, 0),
            "2 properties, 1 test, 1 failure": Counts(3, 0),
            "5 tests, 0 failures, 2 excluded, 1 skipped": Counts(5, 3),
            "4 tests, 0 failures, 4 invalid": Counts(4, 4),
        }
        for line, expected in summaries.items():
            with self.subTest(line=line):
                assert package_tests.read_exunit(Path(), f"Compiling 3 files\n{line}\n") == expected

    def test_the_native_library_is_on_the_search_paths(self) -> None:
        """Go links it, and Go, Java and C# load it."""
        with mock.patch.dict(os.environ, {"LD_LIBRARY_PATH": "/opt/lib", "CGO_LDFLAGS": "-lm"}):
            variables = package_tests.environment()
        library = str(ROOT / "target/release")
        assert variables["LD_LIBRARY_PATH"] == f"{library}{os.pathsep}/opt/lib"
        assert variables["CGO_LDFLAGS"] == f"-L{library} -lm"


class ConsoleTests(unittest.TestCase):
    """Show the output of a runner on a console with a narrow encoding."""

    def test_a_character_the_console_cannot_encode_is_replaced(self) -> None:
        """A character the console cannot encode is replaced, and the returned output keeps it."""
        console = io.TextIOWrapper(io.BytesIO(), encoding="cp1252", newline="\n")
        program = "import sys; sys.stdout.buffer.write('a \\ufffd b'.encode('utf-8'))"
        with contextlib.redirect_stdout(console):
            status, output = package_tests.execute([sys.executable, "-c", program], ROOT)
        assert status == 0
        assert output == "a \ufffd b"
        console.seek(0)
        assert console.read() == "a ? b"


class BindingLegTests(unittest.TestCase):
    """Check the legs of ci-bindings.yaml against the tiers of alef.toml."""

    def setUp(self) -> None:
        """Read the job."""
        workflow = yaml.safe_load((ROOT / WORKFLOW).read_text(encoding="utf-8"))
        self.job = workflow["jobs"]["bindings"]
        jobs = (self.job, workflow["jobs"]["ffi-bindings"])
        assert jobs[0]["steps"] == jobs[1]["steps"]
        self.legs = {leg["language"]: leg for job in jobs for leg in job["strategy"]["matrix"]["include"]}

    def test_every_tier_1_and_tier_2_leg_runs_its_package_tests(self) -> None:
        """Kotlin ships as an extension of the Java artifact, so platforms.toml has no entry for it."""
        bindings = platforms.load(ROOT).bindings
        tested = {name for name, binding in bindings.items() if binding.tier < 3} - NOT_A_PACKAGE | {"kotlin"}
        assert tested == set(SUITES)
        assert {language for language, leg in self.legs.items() if leg.get("package-tests")} == tested
        # ~keep The Rust leg runs only the E2E suite: ci-rust.yaml tests the crates.
        assert {language for language, leg in self.legs.items() if "build" not in leg} == tested | {"rust"}

    def test_only_a_step_that_runs_tests_is_named_test(self) -> None:
        """A build or a lint under the name of a test is a false claim."""
        named = [step for step in self.job["steps"] if re.search(r"\btests?\b", step.get("name", ""), re.IGNORECASE)]
        package, deno = named
        assert package["run"] == "python3 scripts/ci/python/package_tests.py ${{ matrix.language }}"
        assert package["if"] == "matrix.package-tests"
        assert "pnpm run test:deno" in deno["run"]
        assert re.search(r"\^ok \\\| [1-9]\d* passed \\\| 0 failed", deno["run"]), "the step has to count the tests"
        assert "matrix.language == 'wasm'" in deno["if"]

    def test_the_node_suite_runs_the_tests_of_the_package(self) -> None:
        """alef writes the package.json of the binding, so the workspace root declares vitest."""
        command = SUITES["node"].command(Path())
        root = ROOT / command[command.index("--root") + 1]
        assert json.loads((root / "package.json").read_text(encoding="utf-8"))["name"] == "@spikard/node"
        assert list(root.glob("tests/*.test.mjs"))
        workspace = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
        assert "vitest" in workspace["devDependencies"]


if __name__ == "__main__":
    unittest.main()
