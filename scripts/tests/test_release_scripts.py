"""Tests for the platform matrix check, the registry check and the scripts that build release files."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts/ci/release"
sys.path.insert(0, str(SCRIPTS))

import check_platforms  # noqa: E402
import platforms  # noqa: E402
import verify_registries  # noqa: E402

VERSION = "1.2.3-rc.4"
MATRIX = platforms.load(ROOT)
CHECKED_FILES = (
    "platforms.toml",
    "alef.toml",
    platforms.DOCS_PAGE,
    check_platforms.PUBLISH,
    ".github/workflows/publish-pubdev.yaml",
    check_platforms.VERIFY,
    "crates/spikard-node/package.json",
    "packages/csharp/Spikard/runtime.json.template",
    "packages/csharp/Spikard/Spikard.csproj",
)


def run(script: str, *arguments: str, **environment: str) -> subprocess.CompletedProcess[str]:
    """Run one release script the way a workflow does."""
    command = [sys.executable, str(SCRIPTS / script), *arguments]
    return subprocess.run(command, capture_output=True, text=True, check=False, env={**os.environ, **environment})


def check_with(path: str, edit: Callable[[str], str]) -> subprocess.CompletedProcess[str]:
    """Check a copy of the repository files in which one file is edited."""
    with tempfile.TemporaryDirectory() as directory:
        for file in CHECKED_FILES:
            target = Path(directory) / file
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / file, target)
        edited = Path(directory) / path
        before = edited.read_text(encoding="utf-8")
        after = edit(before)
        assert after != before, f"the edit of {path} changed nothing"
        edited.write_text(after, encoding="utf-8")
        return run("check_platforms.py", directory)


def in_job(name: str, edit: Callable[[str], str]) -> Callable[[str], str]:
    """Apply an edit to one job of a workflow only."""
    return lambda text: re.sub(rf"(?ms)^  {name}:\n.*?(?=^  [\w-]+:\n)", lambda job: edit(job[0]), text, count=1)


def without_target(target: str) -> Callable[[str], str]:
    """Drop the one-line matrix row of a target."""
    return lambda text: re.sub(rf"(?m)^ +- \{{[^\n]*target: {target}\b[^\n]*\n", "", text)


def without_key(section: str, key: str) -> Callable[[str], str]:
    """Drop one entry of a JSON object."""

    def edit(text: str) -> str:
        data = json.loads(text)
        del data[section][key]
        return json.dumps(data)

    return edit


class CheckPlatformsTests(unittest.TestCase):
    """The repository agrees with platforms.toml, and every disagreement fails."""

    def assert_rejects(self, path: str, edit: Callable[[str], str], *messages: str) -> None:
        """The check fails after the edit, with every message."""
        result = check_with(path, edit)
        assert result.returncode == 1, result.stdout
        for message in messages:
            assert message in result.stderr, result.stderr

    def test_the_repository_matches_the_file(self) -> None:
        """The committed files pass, and the counts are printed."""
        result = run("check_platforms.py")
        assert (result.returncode, result.stderr) == (0, "")
        assert re.search(r"compared [1-9]\d* facts for 8 targets, .* found 0 errors", result.stdout)

    def test_a_target_removed_from_any_build_matrix_fails(self) -> None:
        """Dropping Windows or macOS from one build job names that job and the target."""
        for binding in MATRIX.bindings.values():
            if binding.key == "ruby":
                continue
            with self.subTest(binding=binding.key):
                target = "aarch64-apple-darwin"
                edit = in_job(binding.build_job, without_target(target))
                self.assert_rejects(check_platforms.PUBLISH, edit, f"job {binding.build_job}: missing {target}")

    def test_a_ruby_target_removed_from_the_matrix_fails(self) -> None:
        """The Ruby rows span several lines."""
        edit = in_job("build-ruby", lambda job: job.replace("target: x86_64-pc-windows-msvc", "target: other", 1))
        self.assert_rejects(check_platforms.PUBLISH, edit, "job build-ruby: missing x86_64-pc-windows-msvc")

    def test_a_tier_1_target_without_a_test_leg_fails(self) -> None:
        """The test job must cover every required target."""
        for name in ("test-python-wheels", "test-node-bindings", "test-ruby-gems"):
            with self.subTest(job=name):
                edit = in_job(name, without_target("aarch64-unknown-linux-musl"))
                self.assert_rejects(check_platforms.PUBLISH, edit, "missing aarch64-unknown-linux-musl")

    def test_a_wrong_name_or_runtime_in_a_matrix_fails(self) -> None:
        """The RID and the PHP versions come from the file too."""
        rid = in_job("build-csharp-natives", lambda job: job.replace("rid: win-x64", "rid: win7-x64"))
        self.assert_rejects(check_platforms.PUBLISH, rid, "rid for x86_64-pc-windows-msvc is win7-x64, not win-x64")
        php = in_job("build-php", lambda job: job.replace('"8.3", ', ""))
        self.assert_rejects(check_platforms.PUBLISH, php, "job build-php: php: missing 8.3")

    def test_a_nightly_toolchain_fails(self) -> None:
        """No publish workflow may name nightly."""
        nightly = in_job("build-php", lambda job: job.replace('toolchain: "1.99.1"', "toolchain: nightly"))
        self.assert_rejects(check_platforms.PUBLISH, nightly, "a nightly toolchain is used on line")

    def test_package_metadata_that_misses_a_target_fails(self) -> None:
        """package.json and runtime.json name every platform package."""
        node = without_key("optionalDependencies", "@spikard/node-linux-x64-musl")
        self.assert_rejects(
            "crates/spikard-node/package.json", node, "optionalDependencies: missing @spikard/node-linux-x64-musl"
        )
        nuget = without_key("runtimes", "osx-arm64")
        self.assert_rejects(
            "packages/csharp/Spikard/runtime.json.template", nuget, "runtime.json.template: missing osx-arm64"
        )

    def test_a_musl_rid_mapped_to_a_glibc_package_fails(self) -> None:
        """An #import of the glibc RID is what made Alpine load a glibc library."""

        def edit(text: str) -> str:
            data = json.loads(text)
            data["runtimes"]["linux-musl-x64"] = {"#import": ["linux-x64"]}
            return json.dumps(data)

        self.assert_rejects(
            "packages/csharp/Spikard/runtime.json.template", edit, "not in platforms.toml: linux-musl-x64"
        )

    def test_a_stale_support_page_fails(self) -> None:
        """The page is generated."""
        self.assert_rejects(platforms.DOCS_PAGE, lambda text: text.replace("yes", "no", 1), "is stale")

    def test_a_test_gated_on_another_registry_fails(self) -> None:
        """Each published-package test waits for its own registry only."""
        edit = in_job("test-python", lambda job: job.replace("outputs.pypi", "outputs.npm"))
        self.assert_rejects(check_platforms.VERIFY, edit, "gate of test-python: missing pypi")

    def test_a_job_the_report_does_not_need_fails(self) -> None:
        """A job outside `needs` could be skipped without a trace."""
        self.assert_rejects(
            check_platforms.VERIFY, lambda text: text.replace("        test-zig,\n", ""), "needs of report: missing"
        )

    def test_a_tier_1_binding_cannot_leave_a_target_out(self) -> None:
        """`unsupported` is for Tier 2 and Tier 3."""
        settings = {"tier": 1, "unsupported": {"x86_64-pc-windows-msvc": "reason"}}
        try:
            platforms.binding_targets("sample", settings, MATRIX.targets)
        except platforms.PlatformError as error:
            message = str(error)
        else:
            message = "accepted"
        assert "must build every required target" in message


class RuntimeJsonTests(unittest.TestCase):
    """runtime.json follows the runtimes that were built."""

    def render(self, rids: list[str]) -> tuple[subprocess.CompletedProcess[str], dict | None]:
        """Render a directory with the given runtimes; None when no file was written."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for rid in rids:
                (root / "runtimes" / rid / "native").mkdir(parents=True)
                (root / "runtimes" / rid / "native/library").write_text("x", encoding="utf-8")
            output = root / "runtime.json"
            result = run(
                "render_runtime_json.py", "--version", VERSION, f"--runtimes={root}/runtimes", f"--output={output}"
            )
            return result, json.loads(output.read_text(encoding="utf-8")) if output.exists() else None

    def test_maps_each_built_rid_to_its_own_package(self) -> None:
        """Every RID has one package of its own, and musl is absent."""
        rids = [target.names["nuget"] for target in MATRIX.bindings["csharp"].targets]
        result, graph = self.render(rids)
        assert result.returncode == 0, result.stderr
        assert graph == {"runtimes": {rid: {"Spikard": {f"Spikard.runtime.{rid}": VERSION}} for rid in rids}}
        assert not any("musl" in rid for rid in graph["runtimes"])

    def test_fails_when_a_runtime_was_not_built(self) -> None:
        """A missing build does not ship a smaller graph."""
        for rids in ([], ["linux-x64"]):
            with self.subTest(rids=rids):
                result, graph = self.render(rids)
                assert (result.returncode, graph) == (1, None)
                assert "expected the runtimes" in result.stderr


def every_wheel(version: str) -> list[str]:
    """A file name for each wheel the matrix expects, and the sdist."""
    wheels = [target.names["wheel"].replace("*", "_2_28") for target in MATRIX.bindings["python"].targets]
    return [f"spikard-{version}.tar.gz", *(f"spikard-{version}-cp311-abi3-{wheel}.whl" for wheel in wheels)]


class VerifyRegistriesTests(unittest.TestCase):
    """The registry check, against canned answers."""

    def missing(self, registry: str, answers: dict[str, object], version: str = VERSION) -> list[str]:
        """The names a check reports as not served; an unknown URL does not exist."""

        def get(url: str) -> bytes | None:
            return json.dumps(answers[url]).encode() if url in answers else None

        entry = MATRIX.registries[registry]
        items = verify_registries.CHECKS[entry.kind](get, entry, version, MATRIX)
        assert items
        return [item.name for item in items if not item.served]

    def test_every_registry_reports_a_version_that_does_not_exist(self) -> None:
        """No registry check passes on empty answers."""
        for name in MATRIX.registries:
            with self.subTest(registry=name):
                assert self.missing(name, {})

    def test_pypi_needs_a_wheel_for_each_target(self) -> None:
        """A full release passes; one without the aarch64 musl wheel does not."""
        url, files = "https://pypi.org/pypi/spikard/1.2.3rc4/json", every_wheel("1.2.3rc4")
        assert self.missing("pypi", {url: {"urls": [{"filename": name} for name in files]}}) == []
        partial = [name for name in files if "musllinux_2_28_aarch64" not in name]
        found = self.missing("pypi", {url: {"urls": [{"filename": name} for name in partial]}})
        assert found == ["wheel *-musllinux*_aarch64.whl"]

    def test_rubygems_needs_a_gem_for_each_target(self) -> None:
        """A release with only the source gem lists every platform gem as missing."""
        url = "https://rubygems.org/api/v1/versions/spikard.json"
        source_only = {url: [{"number": "1.2.3.pre.rc.4", "platform": "ruby"}]}
        assert len(self.missing("rubygems", source_only)) == len(MATRIX.bindings["ruby"].targets)

    def test_nuget_needs_a_runtime_package_for_each_rid(self) -> None:
        """The main package alone is not a release."""
        index = "https://api.nuget.org/v3-flatcontainer/spikard/index.json"
        found = self.missing("nuget", {index: {"versions": [VERSION]}})
        assert found == [
            f"Spikard.runtime.{target.names['nuget']} {VERSION}" for target in MATRIX.bindings["csharp"].targets
        ]

    def test_an_old_version_is_not_the_tagged_one(self) -> None:
        """A registry that serves an earlier version fails, which is how the Kotlin package went missing."""
        index = "https://api.nuget.org/v3-flatcontainer/spikard/index.json"
        assert f"Spikard {VERSION}" in self.missing("nuget", {index: {"versions": ["1.2.2"]}})

    def test_an_unreachable_registry_fails(self) -> None:
        """No answer is not a pass."""
        with mock.patch.object(verify_registries, "fetch", side_effect=verify_registries.RegistryError("HTTP 429")):
            found = verify_registries.verify(MATRIX.registries["hex"], VERSION, MATRIX, 0)
        assert found == ["hex: the registry gave no usable answer"]

    def test_the_output_is_set_when_only_a_platform_artifact_is_missing(self) -> None:
        """The install test of a registry runs as soon as the version resolves, and not before."""
        for version_served in (True, False):
            with self.subTest(version_served=version_served), tempfile.TemporaryDirectory() as directory:
                items = [verify_registries.Item("a", version_served), verify_registries.Item("b", False, False)]
                output = Path(directory) / "output"
                with (
                    mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}),
                    mock.patch.dict(verify_registries.CHECKS, {"hex": lambda *_, items=items: items}),
                ):
                    assert verify_registries.verify(MATRIX.registries["hex"], VERSION, MATRIX, 0)
                assert output.exists() == version_served

    def test_polls_until_the_version_appears(self) -> None:
        """A registry that indexes late passes within the wait."""
        answers = [[verify_registries.Item("a", False)], [verify_registries.Item("a", True)]]
        with mock.patch.object(verify_registries.time, "sleep") as sleep:
            items = verify_registries.poll(lambda: answers.pop(0), 3600)
        assert items == [verify_registries.Item("a", True)]
        sleep.assert_called_once_with(verify_registries.POLL_SECONDS)

    def test_rejects_a_version_that_is_not_semver(self) -> None:
        """A shell fragment never reaches a URL or an output."""
        for version in ("1.2", "v1.2.3", "1.2.3; id", "1.2.3\nregistries=[]", "$(id)"):
            with self.subTest(version=version):
                result = run("verify_registries.py", "--version", version, "--plan")
                assert result.returncode == 1
                assert "must look like" in result.stderr

    def test_the_plan_can_be_limited_to_a_stage(self) -> None:
        """Each stage has registries, together they are all of them, and an unknown stage fails."""
        found = []
        for stage in platforms.STAGES:
            with tempfile.TemporaryDirectory() as directory:
                output = Path(directory) / "output"
                arguments = ("--version=1.2.3", "--plan", f"--stage={stage}")
                assert run("verify_registries.py", *arguments, GITHUB_OUTPUT=str(output)).returncode == 0
                lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
            assert json.loads(lines["registries"])
            found += json.loads(lines["registries"])
        assert sorted(found) == sorted(MATRIX.registries)
        assert run("verify_registries.py", "--version=1.2.3", "--plan", "--stage=registry,none").returncode == 1

    def test_the_plan_lists_every_registry(self) -> None:
        """The workflow matrix is the registry table."""
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            assert run("verify_registries.py", "--version=1.2.3", "--plan", GITHUB_OUTPUT=str(output)).returncode == 0
            lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
        assert (lines["version"], json.loads(lines["registries"])) == ("1.2.3", list(MATRIX.registries))


class ReleaseReportTests(unittest.TestCase):
    """The summary job."""

    def report(self, results: dict[str, str], registries: list[str]) -> subprocess.CompletedProcess[str]:
        """Run the summary for the given job results and selected registries."""
        needs = json.dumps({name: {"result": result} for name, result in results.items()})
        return run("release_report.py", NEEDS=needs, REGISTRIES=json.dumps(registries))

    def test_fails_when_a_job_did_not_run(self) -> None:
        """Skipped and cancelled count as failures, and each is named."""
        for result in ("skipped", "cancelled", "failure"):
            with self.subTest(result=result):
                report = self.report({"verify": "success", "test-node": result}, ["npm"])
                assert report.returncode == 1
                assert f"::error::test-node: {result}" in report.stderr

    def test_a_test_of_a_registry_that_was_not_selected_may_be_skipped(self) -> None:
        """It may not fail, and no other job is excused."""
        assert self.report({"verify": "success", "test-node": "skipped"}, ["pypi"]).returncode == 0
        assert self.report({"verify": "success", "test-node": "failure"}, ["pypi"]).returncode == 1
        assert self.report({"verify": "skipped", "test-node": "skipped"}, ["pypi"]).returncode == 1

    def test_nothing_checked_is_not_a_pass(self) -> None:
        """No job and no registry both fail."""
        assert self.report({}, ["npm"]).returncode == 1
        assert self.report({"verify": "success"}, []).returncode == 1


class PlatformGemTests(unittest.TestCase):
    """The platform gem installs without Rust."""

    def test_holds_the_extension_and_no_sources(self) -> None:
        """The library sits where native.rb looks for it, and nothing is left to compile."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            package = shutil.copytree(ROOT / "packages/ruby", root / "package")
            (root / "spikard_rb.so").write_text("library", encoding="utf-8")
            build = [
                "ruby",
                str(SCRIPTS / "build_platform_gem.rb"),
                "aarch64-linux-musl",
                str(package / "spikard.gemspec"),
                str(root / "spikard_rb.so"),
                str(root / "out"),
            ]
            subprocess.run(build, capture_output=True, check=True)
            (gem,) = (root / "out").glob("*.gem")
            read = (
                "s = Gem::Package.new(ARGV[0]).spec;"
                "puts JSON.generate([s.platform.to_s, s.extensions, s.files, s.dependencies.map(&:name),"
                "RbConfig::CONFIG['ruby_version']])"
            )
            command = ["ruby", "-rjson", "-rrubygems/package", "-e", read, str(gem)]
            output = subprocess.run(command, capture_output=True, text=True, check=True).stdout
        platform, extensions, files, dependencies, abi = json.loads(output)
        assert (platform, extensions, dependencies) == ("aarch64-linux-musl", [], ["sorbet-runtime"])
        assert f"lib/spikard_rb/{abi}/spikard_rb.so" in files
        assert not [file for file in files if file.startswith("ext/")]


if __name__ == "__main__":
    unittest.main()
