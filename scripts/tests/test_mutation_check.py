"""Tests for scripts/ci/python/mutation_check.py."""

from __future__ import annotations

import io
import json
import re
import socket
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import asdict, replace
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import mutation_check  # noqa: E402
from mutation_check import (  # noqa: E402
    ERROR,
    GREEN,
    NOT_APPLICABLE,
    RED,
    SUITES,
    Execution,
    MutationError,
    Names,
    Planned,
    Row,
    Runner,
    Tree,
)

SKIPS = """
languages = ["ruby", "zig"]
[fixtures]
cors = 1
di = 1
path_params = 1
"""
LANGUAGES = ("ruby", "zig")
CATEGORIES = ("cors", "di", "path_params")
HARNESS = "serve(cors, params)\n"

# Reads the harness and writes the report that rspec would. `cors` passes only with its block, and
# `path_params` passes whenever the harness serves. ~keep
RUNNER = """
import json, sys
from pathlib import Path

report, *specs = sys.argv[1:]
harness = Path("app_harness.rb").read_text()
passes = {"cors": "cors" in harness, "path_params": "params" in harness}
examples = [
    {"file_path": f"./{spec}", "full_description": f"{name} works", "status": "passed" if passes[name] else "failed"}
    for spec in specs
    for name in [Path(spec).name.removesuffix("_spec.rb")]
]
Path(report).write_text(json.dumps({"examples": examples}))
sys.exit(any(example["status"] == "failed" for example in examples))
"""


def planned(language: str, category: str, reason: str | None = None) -> Planned:
    """Build the generator's entry for one pair."""
    return Planned(language, category, [] if reason else [category], [], [] if reason else ["fixture"], reason)


PLAN = [
    planned("ruby", "cors"),
    planned("ruby", "di", "the binding has no API for dependency_injection"),
    planned("ruby", "path_params"),
    *(planned("zig", category, "contract suite") for category in CATEGORIES),
]
VARIANTS = {"cors": "serve(params)\n", "path_params": "serve(cors)\n"}


def rows(**statuses: str) -> list[Row]:
    """Build the results that match PLAN, except for the pairs of ruby that are given."""
    defaults = {"cors": RED, "di": NOT_APPLICABLE, "path_params": RED}
    return [
        *(Row("ruby", name, status, "detail", [name]) for name, status in {**defaults, **statuses}.items()),
        *(Row("zig", name, NOT_APPLICABLE, "contract suite") for name in CATEGORIES),
    ]


class FakeRepository(unittest.TestCase):
    """A repository with a ruby suite whose runner is a Python script."""

    def setUp(self) -> None:
        """Create the repository, and stand in for the generator."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        (self.root / "fixtures").mkdir()
        for name in CATEGORIES:
            fixture = [{"id": name, "category": name, "description": name}]
            (self.root / f"fixtures/{name}.json").write_text(json.dumps(fixture))
        (self.root / "fixtures/skips.toml").write_text(SKIPS)
        (self.root / "alef.toml").write_text('[[crates]]\n[crates.test.ruby]\nbefore = "touch prepared"\n')
        self.suite = self.root / "e2e/ruby"
        (self.suite / "spec").mkdir(parents=True)
        for name in CATEGORIES:
            (self.suite / f"spec/{name}_spec.rb").touch()
        self.harness = self.suite / "app_harness.rb"
        self.harness.write_text(HARNESS)
        (self.suite / "runner.py").write_text(RUNNER)

        self.variants = dict(VARIANTS)
        fake = mutation_check.Suite(
            directory="e2e/ruby",
            command=lambda run: [
                *(sys.executable, "runner.py", f"{run.reports}/ruby.json"),
                *run.files("e2e/ruby", "spec/{}_spec.rb"),
            ],
            read=SUITES["ruby"].read,
        )
        for patch in (
            mock.patch.dict(SUITES, {"ruby": fake}),
            mock.patch.object(mutation_check, "ask_generator", self.generate),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def generate(self, _root: Path, command: str, *arguments: str) -> object:
        """Answer like `e2e-mutation`."""
        if command == "plan":
            return [asdict(entry) for entry in PLAN if entry.language in arguments]
        language, *options = arguments
        assert language == "ruby"
        requested = dict(zip(options[::2], options[1::2], strict=True))
        # A replaying handler answers as expected with and without the block. ~keep
        if requested.get("--replay") == requested.get("--remove", requested.get("--replay")):
            return {"e2e/ruby/app_harness.rb": "replay cors params\n"}
        return {"e2e/ruby/app_harness.rb": self.variants[requested["--remove"]]}

    def main(self, *arguments: str) -> tuple[int, str, str]:
        """Run the command line and return its status and output."""
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            status = mutation_check.main(arguments, self.root)
        return status, out.getvalue(), err.getvalue()

    def run_ruby(self, *options: str) -> tuple[int, dict[str, str], str]:
        """Check ruby and return the exit status, the status of each category and the errors."""
        output = self.root / "results/ruby.json"
        status, _, errors = self.main("run", "ruby", "--output", str(output), *options)
        results = json.loads(output.read_text())
        return status, {row["category"]: row["status"] for row in results}, errors


class RunTests(FakeRepository):
    """Check one binding."""

    def test_a_suite_that_needs_its_features_passes(self) -> None:
        """Each category turns red, and the pair without the feature is listed."""
        status, statuses, errors = self.run_ruby()
        assert (status, errors) == (0, "")
        assert statuses == {"cors": RED, "di": NOT_APPLICABLE, "path_params": RED}
        assert (self.root / "prepared").exists(), "the command that builds the binding ran"

    def test_the_generated_harness_is_put_back(self) -> None:
        """No variant stays in the tree."""
        self.run_ruby()
        assert self.harness.read_text() == HARNESS

    def test_a_replaying_handler_fails_the_check(self) -> None:
        """This is the defect that the check exists for."""
        status, statuses, errors = self.run_ruby("--replay", "cors")
        assert status == 1
        assert statuses["cors"] == GREEN
        assert "ruby/cors stayed green without cors: its tests prove nothing" in errors
        assert self.harness.read_text() == HARNESS

    def test_a_variant_that_stays_green_fails_the_check(self) -> None:
        """A registration that the tests do not notice is reported."""
        self.variants["cors"] = "serve(params) # cors\n"
        status, statuses, _ = self.run_ruby()
        assert status == 1
        assert statuses == {"cors": GREEN, "di": NOT_APPLICABLE, "path_params": RED}

    def test_a_harness_that_does_not_serve_is_no_evidence(self) -> None:
        """Every test fails then, which must not count as red."""
        self.variants["cors"] = "raise\n"
        status, statuses, errors = self.run_ruby()
        assert status == 1
        assert statuses["cors"] == ERROR
        assert "ruby/cors could not be judged: the variant is unusable" in errors

    def test_a_category_that_failed_before_is_no_evidence(self) -> None:
        """Its tests cannot turn red."""
        self.harness.write_text("serve(params)\n")
        status, statuses, errors = self.run_ruby()
        assert status == 1
        assert statuses["cors"] == ERROR
        assert "no test of this category passes against the generated harness" in errors

    def test_a_binding_that_does_not_build_is_an_error_for_every_category(self) -> None:
        """No category is dropped from the results."""
        (self.root / "alef.toml").write_text('[[crates]]\n[crates.test.ruby]\nbefore = "exit 3"\n')
        status, statuses, errors = self.run_ruby()
        assert status == 1
        assert statuses == {"cors": ERROR, "di": NOT_APPLICABLE, "path_params": ERROR}
        assert "`bash -c exit 3` exited with status 3" in errors

    def test_a_suite_in_which_nothing_passes_is_reported_as_broken(self) -> None:
        """A build that fails inside the test command is not blamed on each category."""
        self.harness.write_text("raise\n")
        status, statuses, errors = self.run_ruby()
        assert status == 1
        assert statuses == {"cors": ERROR, "di": NOT_APPLICABLE, "path_params": ERROR}
        assert "the binding or its suite did not build or start" in errors

    def test_an_unknown_replay_category_is_an_error(self) -> None:
        """A typo does not run the plain check."""
        status, _, errors = self.main("run", "ruby", "--output", str(self.root / "x.json"), "--replay", "teleport")
        assert status == 1
        assert "there is no category `teleport`" in errors


class ReportTests(FakeRepository):
    """Combine the bindings."""

    def report(self, results: list[Row], plan: list[Planned] | None = None) -> tuple[int, str, str]:
        """Report on some results of ruby, and return the status, the summary and the errors."""
        (self.root / "plan.json").write_text(json.dumps([asdict(entry) for entry in plan or PLAN]))
        mutation_check.write_rows(self.root / "results/ruby/ruby.json", results)
        summary = self.root / "summary.md"
        status, _, errors = self.main(
            *("report", "--plan", str(self.root / "plan.json"), "--results", str(self.root / "results")),
            *("--commit", "0123abc", "--date", "2026-12-25"),
            *("--output", str(self.root / "all.json"), "--summary", str(summary)),
        )
        return status, summary.read_text(), errors

    @staticmethod
    def ruby(**statuses: str) -> list[Row]:
        """Build the results of ruby."""
        return [row for row in rows(**statuses) if row.language == "ruby"]

    def test_every_pair_is_listed(self) -> None:
        """The contract suite has rows although nothing ran for it."""
        status, summary, errors = self.report(self.ruby())
        assert (status, errors) == (0, "")
        assert "6 of 6 pairs listed, 2 run: 2 turned red, 0 still green, 4 not applicable, 0 error" in summary
        assert "| Category | ruby | zig |" in summary
        assert "| cors | turned red | not applicable |" in summary
        report = json.loads((self.root / "all.json").read_text())
        assert (report["commit"], report["date"]) == ("0123abc", "2026-12-25")
        combined = report["rows"]
        assert {(row["language"], row["category"]) for row in combined} == Tree.load(self.root).pairs()

    def test_a_green_category_fails(self) -> None:
        """The report fails on its own, not only the job of the binding."""
        status, summary, errors = self.report(self.ruby(cors=GREEN))
        assert status == 1
        assert "| cors | **still green** | not applicable |" in summary
        assert "ruby/cors stayed green" in errors

    def test_what_the_harness_cannot_register_is_listed_apart(self) -> None:
        """A verdict covers only what was removed."""
        results = [replace(row, not_driven=["server_config"]) if row.category == "cors" else row for row in self.ruby()]
        status, summary, _ = self.report(results)
        assert status == 0
        assert (
            "| ruby/cors | turned red | cors | "
            "detail; not checked, because the harness cannot register it: server_config |"
        ) in summary
        combined = json.loads((self.root / "all.json").read_text())["rows"]
        listed = {row["category"]: row["not_driven"] for row in combined if row["language"] == "ruby"}
        assert listed == {"cors": ["server_config"], "di": [], "path_params": []}

    def test_a_missing_result_fails(self) -> None:
        """A job that died leaves a hole."""
        status, _, errors = self.report([row for row in self.ruby() if row.category != "cors"])
        assert status == 1
        assert "the results list 5 pair(s), but the fixture tree has 6: ruby/cors" in errors
        assert "1 pair(s) ran, but 2 are due: ruby/cors" in errors

    def test_a_new_category_that_the_generator_does_not_plan_fails(self) -> None:
        """The expected number comes from the fixture tree."""
        (self.root / "fixtures/sse.json").write_text('[{"id": "sse", "category": "sse"}]')
        status, _, errors = self.report(self.ruby())
        assert status == 1
        assert "the generator planned 6 pair(s), but the fixture tree has 8: ruby/sse, zig/sse" in errors


class ProblemTests(unittest.TestCase):
    """The checks on the numbers."""

    expected = frozenset((entry.language, entry.category) for entry in PLAN)

    def problems(self, plan: list[Planned], results: list[Row]) -> list[str]:
        """Find the problems of some results."""
        return mutation_check.find_problems(set(self.expected), plan, results)

    def test_matching_results_have_none(self) -> None:
        """This is the state that the other tests break."""
        assert self.problems(PLAN, rows()) == []

    def test_a_pair_that_should_have_run_is_reported(self) -> None:
        """A result cannot call itself not applicable."""
        assert self.problems(PLAN, rows(cors=NOT_APPLICABLE)) == ["1 pair(s) ran, but 2 are due: ruby/cors"]

    def test_a_pair_listed_twice_is_reported(self) -> None:
        """Two result files for one binding do not cancel out a missing one."""
        results = rows()
        assert self.problems(PLAN, [*results, results[0]]) == [
            "the results list 7 pair(s), but the fixture tree has 6: ruby/cors"
        ]

    def test_a_plan_with_nothing_to_run_is_reported(self) -> None:
        """A check that examines nothing does not pass."""
        plan = [planned(entry.language, entry.category, "reason") for entry in PLAN]
        results = rows(cors=NOT_APPLICABLE, path_params=NOT_APPLICABLE)
        assert self.problems(plan, results) == ["no pair has a registration to remove"]

    def test_an_empty_tree_is_reported(self) -> None:
        """An empty match set is not a pass."""
        assert mutation_check.find_problems(set(), [], []) == [
            "the fixture tree has no pair of a binding and a category",
            "no pair has a registration to remove",
        ]


class ReaderTests(unittest.TestCase):
    """Read the results of each runner."""

    names = Names(["cors", "path_params", "sse"])

    def junit(self, xml: str, language: str) -> mutation_check.Outcomes:
        """Read a JUnit report the way a suite does."""
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "report.xml").write_text(xml)
            run = Execution(ROOT, Path(directory), ("cors",), self.names)
            return SUITES[language].read(run, "")

    def test_junit(self) -> None:
        """Failures and errors count as failed, and skipped tests do not count."""
        for language, classname in {
            "python": "e2e.python.tests.test_path_params",
            "node": "tests/path_params.test.ts",
            "java": "dev.spikard.e2e.PathParamsTest",
            "php": "Spikard.Php.E2e.PathParamsTest",
        }.items():
            with self.subTest(language=language):
                xml = (
                    f'<testsuites><testsuite><testcase classname="{classname}" name="a"/>'
                    f'<testcase classname="{classname}" name="b"><failure/></testcase>'
                    f'<testcase classname="{classname}" name="c"><error/></testcase>'
                    f'<testcase classname="{classname}" name="d"><skipped/></testcase>'
                    '<testcase classname="Other" name="e"/></testsuite></testsuites>'
                )
                assert self.junit(xml, language) == {
                    ("path_params", "a"): True,
                    ("path_params", "b"): False,
                    ("path_params", "c"): False,
                }

    def test_trx(self) -> None:
        """The class names the category, and an argument with dots or parentheses does not confuse it."""
        results = "".join(
            f'<UnitTestResult testName="Spikard.E2e.{name}" outcome="{outcome}"/>'
            for name, outcome in (
                ("CorsTests.Fixture(id: &quot;a.b(c)&quot;)", "Passed"),
                ("CorsTests.Fixture(id: &quot;d&quot;)", "Failed"),
                ("PathParamsTests.Fixture(id: &quot;d&quot;)", "Passed"),
                ("SseTests.Fixture(id: &quot;e&quot;)", "NotExecuted"),
                ("Other.Fixture(id: &quot;f&quot;)", "Passed"),
            )
        )
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "report.trx").write_text(f'<TestRun xmlns="urn:trx">{results}</TestRun>')
            run = Execution(ROOT, Path(directory), ("cors",), self.names)
            assert SUITES["csharp"].read(run, "") == {
                ("cors", 'Spikard.E2e.CorsTests.Fixture(id: "a.b(c)")'): True,
                ("cors", 'Spikard.E2e.CorsTests.Fixture(id: "d")'): False,
                ("path_params", 'Spikard.E2e.PathParamsTests.Fixture(id: "d")'): True,
            }

    def test_exunit(self) -> None:
        """The module heading names the category, and the numbered list names the failures."""
        output = (
            "Running ExUnit with seed: 0, max_cases: 1\n\n"
            "E2e.CorsTest [test/cors_test.exs]\n"
            "  * test preflight a request (with a note) [L#9]\r  * test preflight a request (with a note) (1.2ms) [L#9]\n"
            "  * test origin is null [L#20]\r  * test origin is null (0.5ms) [L#20]\n\n"
            "  1) test origin is null (E2e.CorsTest)\n     test/cors_test.exs:20\n\n"
            "E2e.PathParamsTest [test/path_params_test.exs]\n"
            "  * test origin is null [L#3]\r  * test origin is null (0.5ms) [L#3]\n"
            "  * test slow [L#8]\r  * test slow (skipped) [L#8]\n"
        )
        assert mutation_check.read_exunit(output, self.names) == {
            ("cors", "test preflight a request (with a note)"): True,
            ("cors", "test origin is null"): False,
            ("path_params", "test origin is null"): True,
        }

    def test_go(self) -> None:
        """Subtests and skipped tests do not count."""
        output = (
            "=== RUN   Test_Cors\n--- PASS: Test_Cors (0.00s)\n--- FAIL: Test_Null (0.00s)\n"
            "    --- FAIL: Test_Null/sub (0.00s)\n--- SKIP: Test_Gone (0.00s)\n"
        )
        functions = dict.fromkeys(("Test_Cors", "Test_Null", "Test_Gone"), "cors")
        assert mutation_check.read_go(output, functions) == {("cors", "Test_Cors"): True, ("cors", "Test_Null"): False}

    def test_xctest(self) -> None:
        """Both spellings are read, and a start line is no verdict."""
        output = (
            "Test Case '-[SpikardE2ETests.CorsTests testA]' started.\n"
            "Test Case '-[SpikardE2ETests.CorsTests testA]' passed (0.001 seconds).\n"
            "Test Case 'SseTests.testB' failed (0.1 seconds)\n"
            "Test Case 'SseTests.testC' skipped (0.1 seconds)\n"
        )
        assert mutation_check.read_xctest(output, self.names) == {("cors", "testA"): True, ("sse", "testB"): False}

    def test_tests_with_one_name_pass_together(self) -> None:
        """A failure is not hidden by a namesake that passed later."""
        results = iter([("cors", "a", False), ("cors", "a", True), (None, "b", True)])
        assert mutation_check.merge(results) == {("cors", "a"): False}


class RepositoryTests(unittest.TestCase):
    """Compare the script with the repository."""

    def test_every_suite_has_a_test_table(self) -> None:
        """`prepare` reads it."""
        config = tomllib.loads((ROOT / "alef.toml").read_text(encoding="utf-8"))
        assert set(SUITES) <= set(config["crates"][0]["test"])

    def test_every_suite_that_serves_a_binding_is_checked(self) -> None:
        """A suite that stops being a contract suite must get an entry."""
        gaps = json.loads((ROOT / "crates/spikard-e2e-http/binding-gaps.json").read_text(encoding="utf-8"))
        assert set(SUITES) == set(Tree.load(ROOT).languages) - set(gaps["contract_suites"])

    def test_the_workflow_has_one_job_for_each_suite(self) -> None:
        """The report fails when a job is missing; this says so before the schedule does."""
        workflow = (ROOT / ".github/workflows/mutation-check.yaml").read_text(encoding="utf-8")
        assert sorted(re.findall(r"- language: (\w+)", workflow)) == sorted(SUITES)

    def test_the_bindings_workflow_names_the_contract_suites(self) -> None:
        """A job name must not suggest that a suite against the mock server tests the binding."""
        gaps = json.loads((ROOT / "crates/spikard-e2e-http/binding-gaps.json").read_text(encoding="utf-8"))
        workflow = (ROOT / ".github/workflows/ci-bindings.yaml").read_text(encoding="utf-8")
        jobs = workflow[workflow.index("\n  bindings:\n") : workflow.index("\n  support-matrix:\n")]
        named = re.search(r"fromJSON\('(\[[^']*\])'\), matrix\.language\)\s+&& ' \(contract suite\)'", jobs)
        assert named
        legs = {name.replace("-", "_") for name in re.findall(r"- language: ([\w-]+)", jobs)}
        # The Rust suite calls the crate in the test process, and Homebrew has no suite. ~keep
        contracts = set(gaps["contract_suites"]) - {"brew", "rust"}
        assert {name.replace("-", "_") for name in json.loads(named[1])} == legs & contracts
        silent = "The contract suite of Kotlin-Android has no leg and does not run" in workflow
        assert contracts - legs == ({"kotlin_android"} if silent else set())

    def test_the_generated_tests_are_found(self) -> None:
        """The commands select the files and the classes that alef generates."""
        categories = ("body_limits", "json_bodies", "path_params")
        with tempfile.TemporaryDirectory() as directory:
            run = Execution(ROOT, Path(directory), categories, Names(categories))
            commands = {language: suite.command(run) for language, suite in SUITES.items()}
            assert set(run.go_functions().values()) == set(categories)
        assert commands["java"][-1] == "-Dtest=BodyLimitsTest,JsonBodiesTest,PathParamsTest"
        assert commands["php"][-1] == r"/\\(BodyLimitsTest|JsonBodiesTest|PathParamsTest)::/"
        for name in categories:
            java = ROOT / f"e2e/java/src/test/java/dev/spikard/e2e/{mutation_check.pascal(name)}Test.java"
            swift = ROOT / f"e2e/swift_e2e/Tests/SpikardE2ETests/{mutation_check.pascal(name)}Tests.swift"
            assert java.is_file()
            assert swift.is_file()
            assert re.search(commands["swift"][-1], f"SpikardE2ETests.{swift.stem}/testSample")

    def test_a_category_without_generated_tests_is_an_error(self) -> None:
        """A runner without a file argument would run everything."""
        run = Execution(ROOT, ROOT, ("teleport",), Names(["teleport"]))
        with self.assertRaisesRegex(MutationError, "no generated tests at"):  # noqa: PT027
            SUITES["node"].command(run)


# Starts a harness that listens, and then hangs or crashes like a test runner that does not stop it. ~keep
LEAVES_A_HARNESS = """
import subprocess, sys, time
from pathlib import Path

harness = '''
import pathlib, socket, sys, time
server = socket.create_server(("127.0.0.1", 0))
pathlib.Path(sys.argv[1]).write_text(str(server.getsockname()[1]))
time.sleep(120)
'''
port = Path(sys.argv[1])
subprocess.Popen([sys.executable, "-c", harness, str(port)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
while not port.exists() or not port.read_text():
    time.sleep(0.01)
time.sleep(float(sys.argv[2]))
sys.exit(3)
"""


class ExecuteTests(unittest.TestCase):
    """Run a command that starts other processes."""

    def setUp(self) -> None:
        """Choose where the harness writes its port."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.port = Path(directory.name) / "port"

    def execute(self, seconds: int) -> tuple[int, str]:
        """Run a command that leaves its harness behind after some seconds."""
        command = [sys.executable, "-c", LEAVES_A_HARNESS, str(self.port), str(seconds)]
        return mutation_check.execute(command, self.port.parent, {})

    def assert_nothing_listens(self) -> None:
        """The harness of one variant must not answer the tests of the next."""
        with self.assertRaises(ConnectionRefusedError):  # noqa: PT027
            socket.create_connection(("127.0.0.1", int(self.port.read_text())), timeout=5).close()

    def test_a_timeout_stops_the_harness_too(self) -> None:
        """The runner is not the process that holds the port."""
        with (
            mock.patch.object(mutation_check, "SUITE_TIMEOUT_SECONDS", 3),
            self.assertRaisesRegex(MutationError, "did not finish within 3 seconds"),  # noqa: PT027
        ):
            self.execute(120)
        self.assert_nothing_listens()

    def test_a_runner_that_ends_leaves_no_harness(self) -> None:
        """A crashed runner does not stop it either."""
        assert self.execute(0) == (3, "")
        self.assert_nothing_listens()


class ControlTests(unittest.TestCase):
    """Pick the category that shows a variant still serves."""

    def test_the_largest_other_category_is_used(self) -> None:
        """Failed tests do not count."""
        baseline = {
            ("cors", "a"): True,
            ("cors", "b"): True,
            ("di", "a"): True,
            ("sse", "a"): False,
            ("sse", "b"): True,
        }
        assert mutation_check.choose_control(baseline, "path_params") == "cors"
        assert mutation_check.choose_control(baseline, "cors") == "di"

    def test_no_other_passing_category_is_an_error(self) -> None:
        """Then a dead harness and a red category look the same."""
        with self.assertRaises(MutationError):  # noqa: PT027
            mutation_check.choose_control({("cors", "a"): True}, "cors")

    def test_a_runner_result_without_the_tests_is_an_error(self) -> None:
        """Tests that did not run have not failed."""
        baseline = {("cors", "a"): True, ("di", "a"): True}
        runner = mock.create_autospec(Runner, instance=True)
        runner.outcomes.return_value = {("di", "a"): True}
        with self.assertRaisesRegex(MutationError, "did not run against the variant"):  # noqa: PT027
            mutation_check.judge(planned("ruby", "cors"), baseline, runner)


if __name__ == "__main__":
    unittest.main()
