"""Tests for the script that installs a published package and runs its suite, and for the workflow that uses it."""

from __future__ import annotations

import contextlib
import dataclasses
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from collections.abc import Iterator
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))

import pin_test_app  # noqa: E402
import platforms  # noqa: E402
import published_suite  # noqa: E402
import tier_versions  # noqa: E402
from published_suite import APPS, CONTRACT, IN_PROCESS, REAL  # noqa: E402

WORKFLOW = ".github/workflows/test-published-packages.yaml"
VERSION = "0.18.0"
JUNIT = '<testsuites><testcase name="a"/><testcase name="b"><skipped/></testcase><testcase name="c"/></testsuites>'
# ~keep How each generated app starts the server of its package.
HARNESSES = (
    "app_harness.*",
    "cmd/harness/main.go",
    "server/FixtureServer.cs",
    "src/test/**/HarnessMain.java",
    "src/test/**/HarnessMain.kt",
    "Sources/Harness/main.swift",
)
FROM_FILES = {"node", "wasm", "csharp", "rust", "elixir", "dart", "swift_e2e", "zig"}
TESTS = ("tests", "test", "spec", "src/test", "Tests", "src", "server")

# A program that takes the place of uv, bundle, dotnet or cargo. It logs its arguments and acts on the last ones. ~keep
STUB = """#!{python}
import os, pathlib, sys
arguments = sys.argv[1:]
with open(os.environ["STUB_LOG"], "a", encoding="utf-8") as log:
    log.write(" ".join([pathlib.Path(sys.argv[0]).name, *arguments]).replace("\\n", " ") + "\\n")
if any("installed=" in argument for argument in arguments):
    print("installed=" + os.environ["STUB_INSTALLED"])
for argument in arguments:
    if argument.startswith("--junitxml="):
        pathlib.Path(argument.partition("=")[2]).write_text(os.environ["STUB_REPORT"], encoding="utf-8")
        sys.exit(int(os.environ.get("STUB_STATUS", "0")))
"""


def workspace_version() -> str:
    """The version that alef writes into the manifests of this checkout."""
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return manifest["workspace"]["package"]["version"]


@contextlib.contextmanager
def checkout(app: str) -> Iterator[Path]:
    """A directory with the pinned files of one generated app."""
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        (root / "test_apps" / app).mkdir(parents=True)
        for entry in pin_test_app.entries(app):
            name = f"test_apps/{app}/{entry.file}"
            (root / name).write_text((ROOT / name).read_text(encoding="utf-8"), encoding="utf-8")
        yield root


def run_python(
    *, installed: str = VERSION, version: str = VERSION, report: str = JUNIT, status: int = 0
) -> tuple[int, str, str, list[str]]:
    """Run the Python app with a `uv` that installs nothing."""
    out, err = io.StringIO(), io.StringIO()
    with checkout("python") as root:
        program = root / "bin/uv"
        program.parent.mkdir()
        program.write_text(STUB.format(python=sys.executable), encoding="utf-8")
        program.chmod(0o755)
        log = root / "log"
        log.touch()
        environment = {
            "PATH": f"{program.parent}{os.pathsep}{os.environ['PATH']}",
            "STUB_LOG": str(log),
            "STUB_INSTALLED": installed,
            "STUB_REPORT": report,
            "STUB_STATUS": str(status),
        }
        original = published_suite.run
        with (
            mock.patch.object(published_suite, "run", lambda name, wanted: original(name, wanted, root)),
            mock.patch.dict(os.environ, environment),
            mock.patch.object(sys, "stdout", io.TextIOWrapper(io.BytesIO(), write_through=True)) as stdout,
            mock.patch.object(sys, "stderr", io.TextIOWrapper(io.BytesIO(), write_through=True)) as stderr,
        ):
            code = published_suite.main(["python", version])
            for stream, copy in ((stdout, out), (stderr, err)):
                copy.write(stream.buffer.getvalue().decode())
        return code, out.getvalue(), err.getvalue(), log.read_text(encoding="utf-8").splitlines()


class RunTests(unittest.TestCase):
    """The whole script for one app."""

    def test_prints_the_installed_version_and_the_count(self) -> None:
        """The version comes from the installed package, and the report from the suite."""
        code, out, err, log = run_python()
        assert (code, err) == (0, "")
        assert "python: installed spikard 0.18.0" in out
        assert "python: real-binding suite: 3 tests collected, 1 skipped, 2 ran, with spikard 0.18.0" in out
        assert log[0] == "uv sync"
        assert len(log) == 3

    def test_another_installed_version_fails_before_the_suite(self) -> None:
        """A pin that a lockfile or a cache overrides must not pass as a test of the release."""
        code, _, err, log = run_python(installed="0.17.0")
        assert code == 1
        assert "expected spikard 0.18.0, but 0.17.0 is installed" in err
        assert not any("pytest" in line for line in log)

    def test_the_registry_spelling_is_expected(self) -> None:
        """PyPI serves 1.2.3-rc.4 as 1.2.3rc4."""
        assert run_python(version="1.2.3-rc.4", installed="1.2.3rc4")[0] == 0

    def test_a_suite_without_tests_fails(self) -> None:
        """No test case, and only skipped ones."""
        for report in ("<testsuites/>", '<testsuites><testcase name="a"><skipped/></testcase></testsuites>'):
            with self.subTest(report=report):
                code, _, err, _ = run_python(report=report)
                assert code == 1
                assert "no test ran" in err

    def test_a_failing_suite_fails_and_still_prints_the_count(self) -> None:
        """A red suite says how much of it ran."""
        code, out, err, _ = run_python(status=3)
        assert code == 1
        assert "3 tests collected" in out
        assert "the suite failed with exit code 3" in err

    def test_a_suite_that_cannot_run_here_only_loads_the_package(self) -> None:
        """The version is still checked, and the output says that no test ran."""
        app = dataclasses.replace(APPS["python"], build=(["uv", "load"],), not_on=(sys.platform,))
        with mock.patch.dict(APPS, {"python": app}):
            code, out, err, log = run_python()
            assert (code, err) == (0, "")
            assert "so no test ran" in out
            assert log[-1] == "uv load"
            assert len(log) == 3
            assert run_python(installed="0.17.0")[0] == 1

    def test_only_the_elixir_suite_is_left_out_on_windows(self) -> None:
        """Another app must not skip its suite without a decision."""
        assert {name: app.not_on for name, app in APPS.items() if app.not_on} == {"elixir": ("win32",)}
        assert APPS["elixir"].build

    def test_unknown_arguments_fail(self) -> None:
        """An app that does not exist and a version that is not one."""
        for arguments in (["perl", VERSION], ["python", "latest"], ["python"], []):
            with self.subTest(arguments=arguments), contextlib.redirect_stderr(io.StringIO()):
                assert published_suite.main(arguments) == 2


class InstalledVersionTests(unittest.TestCase):
    """Read the version from what each package manager writes or prints."""

    def installed(self, app: str, files: dict[str, str] | None = None, printed: str = "") -> str:
        """Read the version from the given files or the given output."""
        with (
            tempfile.TemporaryDirectory() as directory,
            mock.patch.object(published_suite, "capture", return_value=printed),
        ):
            for name, text in (files or {}).items():
                path = Path(directory) / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            return APPS[app].installed(Path(directory))

    def test_files(self) -> None:
        """The lockfile or manifest of an installed package."""
        nuget = {
            "libraries": {"Spikard/1.2.3": {"type": "package"}, "Spikard.Runtime.linux-x64/9": {"type": "package"}}
        }
        cargo = '[[package]]\nname = "spikard"\nversion = "1.2.3"\nsource = "registry+https://example.invalid"\n'
        pub = '  spikard:\n    dependency: "direct main"\n    description:\n      name: spikard\n'
        cases = {
            "node": ("node_modules/@spikard/node/package.json", '{"version": "1.2.3"}'),
            "wasm": ("node_modules/@spikard/node-wasm/package.json", '{"version": "1.2.3"}'),
            "csharp": ("obj/project.assets.json", json.dumps(nuget)),
            "rust": ("Cargo.lock", cargo + '\n[[package]]\nname = "spikard-core"\nversion = "9.9.9"\n'),
            "elixir": (
                "deps/spikard/hex_metadata.config",
                '{<<"name">>,<<"spikard">>}.\n{<<"version">>,<<"1.2.3">>}.\n',
            ),
            "dart": ("pubspec.lock", f'{pub}    source: hosted\n    version: "1.2.3"\n  test:\n    version: "9"\n'),
            "swift_e2e": (
                ".build/checkouts/spikard/Package.swift",
                (ROOT / "Package.swift").read_text(encoding="utf-8").replace(workspace_version(), "1.2.3"),
            ),
            "zig": ("build.zig.zon", f'.hash = "spikard-1.2.3-{"a" * 44}",'),
        }
        assert set(cases) == FROM_FILES
        for app, (name, text) in cases.items():
            with self.subTest(app=app):
                assert self.installed(app, {name: text}) == "1.2.3"

    def test_output(self) -> None:
        """The answer of the package manager or the language."""
        insight = "dev.spikard:{0}:1.2.3\n  Variant x:\n\ndev.spikard:{0}:1.2.3\n\\--- runtimeClasspath\n"
        cases = {
            "python": "installed=1.2.3\n",
            "ruby": "installed=1.2.3\n",
            "php": "Warning: Module already loaded\n\ninstalled=1.2.3\n",
            "go": "installed=v1.2.3\n",
            "java": "[INFO]    dev.spikard:spikard:jar:1.2.3:compile\n",
            "kotlin": insight.format("spikard-kotlin"),
            "kotlin_android": insight.format("spikard-android"),
        }
        assert set(cases) == set(APPS) - FROM_FILES
        for app, printed in cases.items():
            with self.subTest(app=app):
                assert self.installed(app, printed=printed) == "1.2.3"

    def test_a_package_that_is_not_from_the_registry_fails(self) -> None:
        """A path or a replacement would test this checkout."""
        cases = (
            ("rust", {"Cargo.lock": '[[package]]\nname = "spikard"\nversion = "1.2.3"\n'}, ""),
            ("dart", {"pubspec.lock": '  spikard:\n    source: path\n    version: "1.2.3"\n'}, ""),
            ("go", {}, "installed=v1.2.3 replaced by ../../packages/go\n"),
            ("kotlin", {}, "dev.spikard:spikard-kotlin:1.2.3 FAILED\n"),
            ("zig", {"build.zig.zon": (ROOT / "test_apps/zig/build.zig.zon").read_text(encoding="utf-8")}, ""),
        )
        for app, files, printed in cases:
            with self.subTest(app=app), self.assertRaises(published_suite.PublishedError):  # noqa: PT027
                self.installed(app, files, printed)


class ReleaseSourcesTests(unittest.TestCase):
    """A path that the suite uses from the checkout must have the contents of the release."""

    def test_only_the_contents_of_the_tag_pass(self) -> None:
        """The checkout may be on another commit when the path did not change."""
        app = dataclasses.replace(APPS["php"], sources=("src",))
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            identity = ("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false")

            def git(*arguments: str) -> None:
                command = ["git", *identity, *arguments]
                subprocess.run(command, cwd=root, check=True, capture_output=True)

            def commit(path: str, text: str) -> None:
                (root / path).write_text(text, encoding="utf-8")
                git("add", path)
                git("commit", "--quiet", "--no-verify", "-m", "test")

            def check(version: str) -> None:
                with contextlib.redirect_stdout(io.StringIO()):
                    published_suite.require_release_sources(app, version, root, dict(os.environ))

            (root / "src").mkdir()
            git("init", "--quiet")
            git("remote", "add", "origin", str(root))
            commit("src/App.php", "released")
            git("tag", f"v{VERSION}")
            commit("other", "later")
            check(VERSION)
            commit("src/App.php", "changed")
            for version, message in ((VERSION, "src differs from v0.18.0"), ("9.9.9", "git fetch")):
                with (
                    self.subTest(version=version),
                    self.assertRaisesRegex(published_suite.PublishedError, message),  # noqa: PT027
                ):
                    check(version)

    def test_the_apps_that_reach_into_the_checkout_say_so(self) -> None:
        """The generated file names the path from which it takes a part of the package."""
        for app, name, path in (
            ("php", "composer.json", "../../packages/php/src/"),
            ("kotlin_android", "build.gradle.kts", "../../crates/spikard-jni/Cargo.toml"),
        ):
            with self.subTest(app=app):
                assert f'"{path}"' in (ROOT / "test_apps" / app / name).read_text(encoding="utf-8")
                assert any(path.startswith(f"../../{source}") for source in APPS[app].sources)
        assert [name for name, app in APPS.items() if app.sources] == ["php", "kotlin_android"]


class CountTests(unittest.TestCase):
    """Read the summary of the runners that package_tests.py does not know."""

    def test_summaries(self) -> None:
        """Every runner reports the tests it skipped."""
        cargo = "test result: ok. 4 passed; 0 failed; 1 ignored; 0 measured\ntest result: FAILED. 1 passed; 2 failed; 0 ignored\n"
        xctest = "\t Executed 3 tests, with 0 failures\n\t Executed 9 tests, with 2 tests skipped and 0 failures\n"
        zig = "Build Summary: 9/9 steps succeeded (1 skipped); 7/8 tests passed (1 skipped)\n"
        cases = (
            (published_suite.read_cargo, cargo, (8, 1)),
            (published_suite.read_xctest, xctest, (9, 2)),
            (published_suite.read_zig, zig, (8, 1)),
            (published_suite.read_zig, "Build Summary: 3/3 steps succeeded; 8/8 tests passed\n", (8, 0)),
        )
        for read, output, expected in cases:
            with self.subTest(output=output):
                counts = read(Path(), output)
                assert (counts.collected, counts.skipped) == expected

    def test_no_summary_is_an_error(self) -> None:
        """A build without tests must not count as a pass."""
        readers = (published_suite.read_cargo, published_suite.read_xctest, published_suite.read_zig)
        for read in readers:
            with self.subTest(read=read.__name__), self.assertRaises(published_suite.CountError):  # noqa: PT027
                read(Path(), "Build Summary: 3/3 steps succeeded\n")

    def test_dart(self) -> None:
        """Hidden events load a file and are not tests."""
        done = [
            {"type": "testDone", "hidden": hidden, "skipped": skipped} for hidden, skipped in ((1, 0), (0, 1), (0, 0))
        ]
        with tempfile.TemporaryDirectory() as directory:
            text = "\n".join(json.dumps(event) for event in [{"type": "start"}, *done])
            (Path(directory) / "dart.json").write_text(text, encoding="utf-8")
            counts = published_suite.read_dart(Path(directory), "")
        assert (counts.collected, counts.skipped) == (2, 1)


class AppTests(unittest.TestCase):
    """Check the table against the generated apps."""

    def test_every_app_can_be_pinned(self) -> None:
        """A sed that matches nothing left some jobs on an old version. `go get` pins the Go module."""
        assert set(APPS) - set(pin_test_app.PINS) == {"go"}
        for app in pin_test_app.PINS:
            with self.subTest(app=app):
                path = ROOT / "test_apps" / app / pin_test_app.PINS[app].file
                assert "9.8.7" in pin_test_app.pin(path.read_text(encoding="utf-8"), app, "9.8.7")

    def test_the_crate_can_be_pinned_with_and_without_a_table(self) -> None:
        """The generator writes a table only when the crate needs features."""
        assert pin_test_app.pin('spikard = "0.1.0"\n', "rust", "1.2.3") == 'spikard = "=1.2.3"\n'
        table = 'spikard = { version = "0.1.0", features = ["di"] }\n'
        assert pin_test_app.pin(table, "rust", "1.2.3") == table.replace("0.1.0", "=1.2.3")

    def test_the_version_follows_the_tier(self) -> None:
        """From 1.0.0 a Tier 2 or Tier 3 package has a marker, and the release tag has none."""
        expected = {
            "python": ("1.0.0", "1.0.0"),
            "rust": ("1.0.0", "1.0.0"),
            "php": ("1.0.0", "1.0.0"),
            "java": ("1.0.0-rc.100", "1.0.0-rc.100"),
            "zig": ("1.0.0", "1.0.0-rc.100"),
        }
        tiers = dict.fromkeys(tier_versions.LANGUAGES, 2) | {"python": 1, "zig": 3}
        for app, wanted in expected.items():
            with self.subTest(app=app), mock.patch.object(tier_versions, "tiers", return_value=tiers):
                assert published_suite.versions(APPS[app], "1.0.0") == wanted

    def test_the_kind_is_what_the_app_does(self) -> None:
        """A suite is `real-binding` when its app has a harness and its tests ask for the address of that harness.

        When a contract suite moves to its binding, this fails until the table and the job name say so.
        """
        for name, app in APPS.items():
            with self.subTest(app=name):
                root = ROOT / "test_apps" / name
                files = [path for directory in TESTS for path in (root / directory).rglob("*") if path.is_file()]
                harness = any(True for pattern in HARNESSES for _ in root.glob(pattern))
                # ~keep Go keeps its tests next to go.mod.
                files += root.glob("*_test.go")
                assert files
                asks = any("SUT_URL" in path.read_text(encoding="utf-8", errors="replace") for path in files)
                expected = IN_PROCESS if name == "rust" else REAL if harness and asks else CONTRACT
                assert app.kind == expected

    def test_the_go_library_is_installed_where_the_module_is_imported(self) -> None:
        """Go links with the flags in the packages of a program, so cmd/setup must write them into the right one."""
        root = ROOT / "test_apps/go"
        users = {path.parent for path in root.rglob("*.go") if f'"{published_suite.GO_MODULE}"' in path.read_text()}
        setup, build = APPS["go"].build
        assert setup[2] == f"{published_suite.GO_MODULE}/cmd/setup"
        assert {root / setup[-1]} == users
        assert "print-env" not in " ".join(setup)
        assert build[1] == "build"

    def test_a_contract_suite_gets_a_mock_server(self) -> None:
        """Without it every request of the suite fails."""
        assert [name for name, app in APPS.items() if app.kind == CONTRACT and not app.mock_server] == []

    def test_the_mock_server_is_built_from_the_checkout(self) -> None:
        """The crate in test_apps/rust would need crates.io, so a missing crate would fail the other packages too."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            built = root / published_suite.MOCK_SERVER_CRATE / "target/release" / published_suite.MOCK_SERVER
            built.parent.mkdir(parents=True)
            built.write_text("server", encoding="utf-8")
            with mock.patch.object(published_suite, "step") as step:
                published_suite.build_mock_server(root, {})
            assert "e2e/rust/Cargo.toml" in step.call_args.args[0]
            copy = root / published_suite.MOCK_SERVER_COPY / published_suite.MOCK_SERVER
            assert copy.read_text(encoding="utf-8") == "server"
        manifest = (ROOT / published_suite.MOCK_SERVER_CRATE / "Cargo.toml").read_text(encoding="utf-8")
        assert 'spikard = { path = "' in manifest


class WorkflowTests(unittest.TestCase):
    """Check the test jobs of test-published-packages.yaml."""

    def setUp(self) -> None:
        """Read the jobs."""
        jobs = yaml.safe_load((ROOT / WORKFLOW).read_text(encoding="utf-8"))["jobs"]
        self.jobs = {name: job for name, job in jobs.items() if name.startswith("test-")}

    def test_every_job_runs_one_suite(self) -> None:
        """Every app has a job, and the last step of a job is the script that prints the version and the count."""
        found = {}
        for name, job in self.jobs.items():
            command = job["steps"][-1]["run"]
            match = re.fullmatch(r'python3 scripts/ci/release/published_suite\.py (\w+) "\$VERSION"', command)
            assert match, f"{name} ends with {command}"
            assert job["steps"][-1]["env"] == {"VERSION": "${{ needs.prepare.outputs.version }}"}
            found[match[1]] = job
        assert set(found) == set(APPS)
        assert len(found) == len(self.jobs)
        for app, job in found.items():
            with self.subTest(app=app):
                assert job["name"].lower().startswith(f"{APPS[app].kind} test of the ")

    def test_the_registry_table_names_every_job(self) -> None:
        """One registry gates one job."""
        jobs = [entry.test_job for entry in platforms.load(ROOT).registries.values() if entry.test_job]
        assert sorted(jobs) == sorted(self.jobs)


if __name__ == "__main__":
    unittest.main()
