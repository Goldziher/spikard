"""Tests for the platform matrix check, the registry check and the scripts that build release files."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from collections.abc import Callable
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts/ci/release"
sys.path.insert(0, str(SCRIPTS))

import changelog  # noqa: E402
import check_platforms  # noqa: E402
import pin_test_app  # noqa: E402
import platforms  # noqa: E402
import published_suite  # noqa: E402
import release_report  # noqa: E402
import verify_registries  # noqa: E402
import version_pins  # noqa: E402

VERSION = "1.2.3-rc.4"
MATRIX = platforms.load(ROOT)
CHECKED_FILES = (
    "platforms.toml",
    "alef.toml",
    platforms.DOCS_PAGE,
    check_platforms.PUBLISH,
    ".github/workflows/publish-pubdev.yaml",
    check_platforms.VERIFY,
    check_platforms.MISE,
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

    def test_a_ruby_version_without_an_extension_fails(self) -> None:
        """The gems hold, and are tested on, every Ruby version of the file."""
        for job, old, message in (
            ("build-ruby", 'ruby: ["3.3", ', "job build-ruby: ruby: missing 3.3"),
            ("package-ruby", '"3.3 ', "job package-ruby: RUBY_VERSIONS: missing 3.3"),
            ("test-ruby-gems", 'ruby: ["3.3", ', "versions of test-ruby-gems: missing 3.3"),
        ):
            with self.subTest(job=job):
                new = old.replace('"3.3", ', "").replace("3.3 ", "")
                edit = in_job(job, lambda text, old=old, new=new: text.replace(old, new, 1))
                self.assert_rejects(check_platforms.PUBLISH, edit, message)

    def test_an_excluded_matrix_leg_fails(self) -> None:
        """An exclusion would remove legs that the coverage check still counts."""

        def exclude(job: str) -> str:
            return re.sub(r"(\n( +)matrix:\n)( +)", r'\1\3exclude: [{ruby: "3.3"}]\n\3', job, count=1)

        for name in ("build-ruby", "test-ruby-gems"):
            with self.subTest(job=name):
                self.assert_rejects(check_platforms.PUBLISH, in_job(name, exclude), f"job {name}: excludes matrix legs")

    def test_a_tier_1_target_without_a_test_leg_fails(self) -> None:
        """The test job must cover every required target."""
        for name in ("test-python-wheels", "test-node-bindings", "test-ruby-gems"):
            with self.subTest(job=name):
                edit = in_job(name, without_target("aarch64-unknown-linux-musl"))
                self.assert_rejects(check_platforms.PUBLISH, edit, "missing aarch64-unknown-linux-musl")

    def test_the_go_installer_is_tested_on_every_go_target(self) -> None:
        """Go is Tier 2 and names a test job, which covers each target of the binding."""
        edit = in_job("test-go-setup", without_target("x86_64-pc-windows-msvc"))
        self.assert_rejects(check_platforms.PUBLISH, edit, "test job of go: missing x86_64-pc-windows-msvc")

    def test_a_wrong_name_or_runtime_in_a_matrix_fails(self) -> None:
        """The RID and the PHP versions come from the file too."""
        rid = in_job("build-csharp-natives", lambda job: job.replace("rid: win-x64", "rid: win7-x64"))
        self.assert_rejects(check_platforms.PUBLISH, rid, "rid for x86_64-pc-windows-msvc is win7-x64, not win-x64")
        php = in_job("build-php", lambda job: job.replace('"8.3", ', ""))
        self.assert_rejects(check_platforms.PUBLISH, php, "job build-php: php: missing 8.3")

    def test_a_wrong_gem_platform_in_the_package_job_fails(self) -> None:
        """The gem is named after the row of the package job, not of the build job."""
        edit = in_job("package-ruby", lambda job: job.replace("gem_platform: arm64-darwin", "gem_platform: arm64"))
        self.assert_rejects(
            check_platforms.PUBLISH,
            edit,
            "job package-ruby: gem_platform for aarch64-apple-darwin is arm64, not arm64-darwin",
        )

    def test_targets_included_next_to_a_runtime_axis_fail(self) -> None:
        """Such rows do not cross with the axis, so that a version lacks a target."""

        def include(job: str) -> str:
            return re.sub(r"(\n( +)matrix:\n)( +)", r"\1\3include: [{target: x86_64-unknown-linux-gnu, os: ubuntu-24.04}]\n\3", job, count=1)

        self.assert_rejects(
            check_platforms.PUBLISH,
            in_job("build-php", include),
            "job build-php: takes targets from `include` next to the php axis",
        )

    def test_a_platform_included_next_to_the_ruby_axis_of_the_test_job_fails(self) -> None:
        """The included platform runs without a Ruby version."""
        row = "{platform: {os: windows-latest, target: x86_64-pc-windows-msvc}}"

        def include(job: str) -> str:
            return re.sub(r"(\n( +)matrix:\n)( +)", rf"\1\3include: [{row}]\n\3", job, count=1)

        self.assert_rejects(
            check_platforms.PUBLISH,
            in_job("test-ruby-gems", include),
            "job test-ruby-gems: takes targets from `include` next to the ruby axis",
        )

    def test_a_nightly_toolchain_fails(self) -> None:
        """No publish workflow may name nightly."""
        nightly = in_job("build-php", lambda job: job.replace('toolchain: "1.101.0"', "toolchain: nightly"))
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

    def test_a_language_version_without_a_test_fails(self) -> None:
        """A version on the support page is one that the published package was installed on."""
        for job, old, new, message in (
            ("test-python", ', "3.14"]', "]", "tested for python: missing 3.14"),
            ("test-php", '"8.4", "8.5"', '"8.4"', "tested for php: missing 8.5"),
            ("test-elixir", 'elixir-version: "1.17"', 'elixir-version: "1.18"', "tested for elixir: missing 1.17"),
            ("test-java", "tools: java", "tools: java=21", "tested for java: missing 25"),
        ):
            with self.subTest(job=job):
                edit = in_job(job, lambda text, old=old, new=new: text.replace(old, new, 1))
                self.assert_rejects(check_platforms.VERIFY, edit, message)
        self.assert_rejects(
            check_platforms.MISE,
            lambda text: re.sub(r'(?m)^go = "[\d.]+"', 'go = "1.28.0"', text),
            "tested for go: missing 1.27",
            "not in platforms.toml: 1.28.0",
        )

    def test_a_build_against_another_glibc_fails(self) -> None:
        """The support page would promise a system on which the package does not load."""
        for job, old, new, message in (
            ("build-node", "use_napi_cross: true", "use_napi_cross: false", "build-node: not in platforms.toml"),
            ("build-python", "manylinux2014", "manylinux_2_28", "build-python: not in platforms.toml"),
            ("build-ruby", "image: bookworm", "image: trixie", "build-ruby: not in platforms.toml"),
            ("build-php", "os: ubuntu-24.04,", "os: ubuntu-latest,", "build-php: not in platforms.toml"),
            ("build-cli", 'glibc-version: "2.28"', 'glibc-version: "2.35"', "build-cli: missing 2.28"),
        ):
            with self.subTest(job=job):
                edit = in_job(job, lambda text, old=old, new=new: text.replace(old, new, 1))
                self.assert_rejects(check_platforms.PUBLISH, edit, f"glibc of {message}")

    def test_a_tier_1_binding_cannot_leave_a_target_out(self) -> None:
        """`unsupported` is for Tier 2 and Tier 3."""
        settings = {"unsupported": {"x86_64-pc-windows-msvc": "reason"}}
        try:
            platforms.binding_targets("sample", 1, settings, MATRIX.targets)
        except platforms.PlatformError as error:
            message = str(error)
        else:
            message = "accepted"
        assert "must build every required target" in message


class PinTestAppTests(unittest.TestCase):
    """The published-package tests install the version they are given."""

    def pin(self, app: str, version: str, edit: Callable[[str], str] = str) -> tuple[int, str, str]:
        """Pin a copy of the committed app. Returns the exit code, the errors and the file."""
        source = Path("test_apps") / app / pin_test_app.PINS[app].file
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / source
            target.parent.mkdir(parents=True)
            for entry in pin_test_app.entries(app)[1:]:
                shutil.copy(ROOT / source.with_name(entry.file), target.with_name(entry.file))
            target.write_text(edit((ROOT / source).read_text(encoding="utf-8")), encoding="utf-8")
            result = run("pin_test_app.py", app, version, directory)
            return result.returncode, result.stderr, target.read_text(encoding="utf-8")

    def test_every_app_names_the_version_and_nothing_else_changes(self) -> None:
        """The committed apps are the input, so a new layout fails here before it fails in a release."""
        for app, entry in pin_test_app.PINS.items():
            with self.subTest(app=app):
                before = (ROOT / "test_apps" / app / entry.file).read_text(encoding="utf-8").splitlines()
                code, errors, text = self.pin(app, VERSION)
                assert (code, errors) == (0, "")
                changed = [line for line in text.splitlines() if line not in before]
                assert changed
                assert all(VERSION in line for line in changed), changed
                assert len(text.splitlines()) == len(before)
        assert "pytest>=7.4" in self.pin("python", VERSION)[2]
        pinned = tomllib.loads(self.pin("rust", VERSION)[2])["dependencies"]["spikard"]
        assert (pinned["version"] if isinstance(pinned, dict) else pinned) == f"={VERSION}"

    def test_an_app_without_the_pin_fails(self) -> None:
        """A replacement that matches nothing would test the version of the committed app."""
        for app, entry in pin_test_app.PINS.items():
            with self.subTest(app=app):
                code, errors, _ = self.pin(
                    app, VERSION, lambda text, lead=entry.lead: re.sub(lead, "other", text, flags=re.MULTILINE)
                )
                assert code == 1
                assert "found 0" in errors

    def test_pnpm_installs_a_version_that_was_just_published(self) -> None:
        """The exemption from the minimum release age covers the pinned version, also with the marker of a tier."""
        node = yaml.safe_load((ROOT / "test_apps/node/pnpm-workspace.yaml").read_text(encoding="utf-8"))
        assert node["minimumReleaseAgeExclude"] == ["@spikard/*"]
        with tempfile.TemporaryDirectory() as directory:
            manifest, settings = (
                Path(directory) / "test_apps/wasm" / name for name in ("package.json", "pnpm-workspace.yaml")
            )
            manifest.parent.mkdir(parents=True)
            for path in (manifest, settings):
                shutil.copy(ROOT / path.relative_to(directory), path)
            result = run("pin_test_app.py", "wasm", "1.0.0-rc.100", directory)
            assert (result.returncode, result.stderr) == (0, "")
            exempt = yaml.safe_load(settings.read_text(encoding="utf-8"))["minimumReleaseAgeExclude"]
            assert exempt == ["@spikard/node-wasm@1.0.0-rc.100"]
            before = manifest.read_text(encoding="utf-8")
            settings.write_text("packages: []\n", encoding="utf-8")
            result = run("pin_test_app.py", "wasm", "1.2.3", directory)
            assert result.returncode == 1
            assert "test_apps/wasm/pnpm-workspace.yaml must name the version 1 times, found 0" in result.stderr
            assert manifest.read_text(encoding="utf-8") == before

    def test_a_rust_pin_is_found_in_both_forms_of_a_dependency(self) -> None:
        """alef writes a table when the crate needs a feature, and a string when it does not."""
        for before, after in (
            ('spikard = "0.1.2"\n', 'spikard = "=1.2.3"\n'),
            (
                'spikard = { version = "0.1.2", features = ["di"] }\n',
                'spikard = { version = "=1.2.3", features = ["di"] }\n',
            ),
        ):
            with self.subTest(before=before):
                assert pin_test_app.pin(before, "rust", "1.2.3") == after

    def test_the_go_app_installs_the_library_where_the_module_is_imported(self) -> None:
        """Go links a program with the flags in its packages, so cmd/setup must write them into the right one."""
        module, app = "github.com/Goldziher/spikard/packages/go", ROOT / "test_apps/go"
        users = {path.parent for path in app.rglob("*.go") if f'"{module}"' in path.read_text(encoding="utf-8")}
        steps = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]["test-apps:go"]["run"]
        setup = [step for step in steps if "/cmd/setup" in step]
        assert len(setup) == 1
        assert setup[0].startswith(f"go run {module}/cmd/setup -dir ")
        assert users == {app / setup[0].split()[-1]}
        assert steps.index(setup[0]) < next(index for index, step in enumerate(steps) if step.startswith("go build"))
        rehearsal = (ROOT / ".github/workflows/release-rehearsal.yaml").read_text(encoding="utf-8")
        assert "-print-env" not in rehearsal
        assert "mise run test-apps:go" in rehearsal
        build = [" ".join(command) for command in published_suite.APPS["go"].build]
        assert build == [step for step in steps if step in setup or step.startswith("go build")]

    def test_the_php_job_installs_the_extension_before_the_suite(self) -> None:
        """run_tests.php ends with an error when the extension is missing, and Composer cannot install it.

        composer.lock holds a PHPUnit that the oldest PHP cannot run, so Composer must resolve again.
        """
        jobs = yaml.safe_load((ROOT / check_platforms.VERIFY).read_text(encoding="utf-8"))["jobs"]
        steps = [step.get("run", step.get("uses", "")) for step in jobs["test-php"]["steps"]]
        order = ("setup-php@", "setup-rust@", 'published_suite.py php "$VERSION"')
        found = [index for part in order for index, step in enumerate(steps) if part in step]
        assert len(found) == len(order)
        assert found == sorted(found)
        assert published_suite.APPS["php"].install("1.2.3") == [
            ["bash", "install.sh", "1.2.3"],
            ["composer", "update", "--no-interaction"],
        ]

    def test_the_workflow_pins_every_app(self) -> None:
        """published_suite.py pins the app it is given, and no other substitution is left in the workflow.

        `go get` pins the Go module, so that app needs no pin.
        """
        text = (ROOT / check_platforms.VERIFY).read_text(encoding="utf-8")
        assert sorted(re.findall(r"published_suite\.py (\w+) ", text)) == sorted([*pin_test_app.PINS, "go"])
        assert not re.search(r"\b(sed|perl) -", text)

    def test_an_unknown_app_or_version_is_refused(self) -> None:
        """Nothing else reaches a file."""
        assert run("pin_test_app.py", "cobol", "1.2.3").returncode == 1
        assert run("pin_test_app.py", "python", '1.2.3", "x').returncode == 1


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

    def test_packagist_needs_every_package(self) -> None:
        """One package of two is not a release."""
        entry = MATRIX.registries["packagist"]._replace(packages=("goldziher/spikard", "goldziher/spikard-app"))
        url = "https://repo.packagist.org/p2/goldziher/spikard.json"
        served = json.dumps({"packages": {"goldziher/spikard": [{"version": f"v{VERSION}"}]}}).encode()
        items = verify_registries.check_packagist(
            lambda asked: served if asked == url else None, entry, VERSION, MATRIX
        )
        assert [item.name for item in items if not item.served] == [f"goldziher/spikard-app {VERSION}"]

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
                arguments = ("--version=0.9.0", "--plan", f"--stage={stage}")
                assert run("verify_registries.py", *arguments, GITHUB_OUTPUT=str(output)).returncode == 0
                lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
            assert json.loads(lines["registries"])
            found += json.loads(lines["registries"])
        assert sorted(found) == sorted(MATRIX.registries)
        assert run("verify_registries.py", "--version=0.9.0", "--plan", "--stage=registry,none").returncode == 1

    def test_the_plan_lists_every_registry(self) -> None:
        """The workflow matrix is the registry table."""
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            assert run("verify_registries.py", "--version=0.9.0", "--plan", GITHUB_OUTPUT=str(output)).returncode == 0
            lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
        assert (lines["version"], json.loads(lines["registries"])) == ("0.9.0", list(MATRIX.registries))

    def test_a_candidate_is_not_expected_on_homebrew(self) -> None:
        """publish.yaml writes the formula for a stable version only, so nothing may wait for it."""
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            result = run("verify_registries.py", "--version=1.0.0-rc.1", "--plan", GITHUB_OUTPUT=str(output))
            lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
        assert "not checked: homebrew" in result.stdout
        expected = [name for name in MATRIX.registries if name != "homebrew"]
        assert json.loads(lines["registries"]) == expected
        assert run("verify_registries.py", "--version=1.0.0-rc.1", "--plan", "homebrew").returncode == 1


class HomebrewFormulaTests(unittest.TestCase):
    """The formula that update-homebrew-formula.sh writes."""

    def test_the_binary_runs_on_the_oldest_macos_of_the_bottle(self) -> None:
        """The bottle action refuses a binary for a newer macOS than its floor, macOS 15 by default."""
        with tempfile.TemporaryDirectory() as directory:
            formula = Path(directory) / "Formula/spikard.rb"
            formula.parent.mkdir()
            formula.write_text("old", encoding="utf-8")
            values = {"TAG": "v1.2.3", "VERSION": "1.2.3", "TAP_DIR": directory, "REVISION": "a" * 40}
            script = str(ROOT / "scripts/publish/update-homebrew-formula.sh")
            subprocess.run(["bash", script], env={**os.environ, **values}, check=True, capture_output=True)  # noqa: S607
            text = formula.read_text(encoding="utf-8")
        assert 'version "1.2.3"' in text
        target = text.index('ENV["MACOSX_DEPLOYMENT_TARGET"] = "15.0" if OS.mac?')
        assert text.index("def install") < target < text.index('system "cargo", "install"')
        publish = yaml.safe_load((ROOT / ".github/workflows/publish.yaml").read_text(encoding="utf-8"))["jobs"]
        steps = publish["homebrew-bottles"]["steps"]
        build = next(step for step in steps if "homebrew-build-bottles@" in step.get("uses", ""))
        assert "bottle-floor" not in build["with"], "another floor needs another deployment target"
        tags = [leg["bottle_tag"] for leg in publish["homebrew-bottles"]["strategy"]["matrix"]["include"]]
        assert tags == ["arm64_sequoia", "x86_64_linux", "arm64_linux"]


class PublishedPythonLockTests(unittest.TestCase):
    """mise installs a Python that no lock entry names without checking its download."""

    def test_every_python_of_the_published_test_is_locked(self) -> None:
        """Each matrix version has a pin in mise.ci.toml and a checksum for it in mise.ci.lock."""
        workflow = yaml.safe_load((ROOT / check_platforms.VERIFY).read_text(encoding="utf-8"))
        matrix = workflow["jobs"]["test-python"]["strategy"]["matrix"]["python-version"]
        pins = tomllib.loads((ROOT / "mise.ci.toml").read_text(encoding="utf-8"))["tools"]["python"]
        lock = tomllib.loads((ROOT / "mise.ci.lock").read_text(encoding="utf-8"))["tools"]["python"]
        self.assertEqual(sorted(matrix), sorted(pin.rsplit(".", 1)[0] for pin in pins))
        locked = {entry["version"]: entry for entry in lock}
        self.assertEqual(sorted(pins), sorted(locked))
        for version in pins:
            with self.subTest(version=version):
                platform_entries = [value for key, value in locked[version].items() if key.startswith("platforms.")]
                self.assertTrue(platform_entries)
                self.assertTrue(all(entry["checksum"].startswith("sha256:") for entry in platform_entries))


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

    def test_the_go_link_job_follows_the_go_registry(self) -> None:
        """It has the gate of test-go, and is excused only with it."""
        jobs = check_platforms.read_workflow(ROOT, check_platforms.VERIFY)["jobs"]
        for name, registry in release_report.EXTRA_JOBS.items():
            with self.subTest(job=name):
                assert jobs[name]["if"] == jobs[MATRIX.registries[registry].test_job]["if"]
                assert self.report({"verify": "success", name: "skipped"}, ["npm"]).returncode == 0
                assert self.report({"verify": "success", name: "skipped"}, [registry]).returncode == 1

    def test_nothing_checked_is_not_a_pass(self) -> None:
        """No job and no registry both fail."""
        assert self.report({}, ["npm"]).returncode == 1
        assert self.report({"verify": "success"}, []).returncode == 1


class PlatformGemTests(unittest.TestCase):
    """The platform gem installs without Rust."""

    def build(self, root: Path, abis: list[str], *versions: str) -> subprocess.CompletedProcess[str]:
        """Package one stand-in extension for each ABI."""
        package = shutil.copytree(ROOT / "packages/ruby", root / "package")
        for abi in abis:
            (root / "ext" / abi).mkdir(parents=True)
            (root / "ext" / abi / "spikard_rb.so").write_text("library", encoding="utf-8")
        command = [
            "ruby",
            str(SCRIPTS / "build_platform_gem.rb"),
            "aarch64-linux-musl",
            str(package / "spikard.gemspec"),
            str(root / "ext"),
            str(root / "out"),
            *versions,
        ]
        return subprocess.run(command, capture_output=True, text=True, check=False)

    def test_holds_every_extension_and_no_sources(self) -> None:
        """Each library sits where native.rb looks for it, and nothing is left to compile."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            result = self.build(root, ["3.3.0", "3.4.0", "4.0.0"], "3.3", "3.4", "4.0")
            assert result.returncode == 0, result.stderr
            assert "found 3 extensions" in result.stdout
            (gem,) = (root / "out").glob("*.gem")
            read = (
                "s = Gem::Package.new(ARGV[0]).spec;"
                "puts JSON.generate([s.platform.to_s, s.extensions, s.files, s.dependencies.map(&:name),"
                "s.required_ruby_version.to_s])"
            )
            command = ["ruby", "-rjson", "-rrubygems/package", "-e", read, str(gem)]
            output = subprocess.run(command, capture_output=True, text=True, check=True).stdout
        platform, extensions, files, dependencies, required = json.loads(output)
        assert (platform, extensions, dependencies) == ("aarch64-linux-musl", [], ["sorbet-runtime"])
        for abi in ("3.3.0", "3.4.0", "4.0.0"):
            assert f"lib/spikard_rb/{abi}/spikard_rb.so" in files
        assert ">= 3.3" in required
        assert "< 4.1.dev" in required
        assert not [file for file in files if file.startswith("ext/")]

    def test_a_missing_extension_fails(self) -> None:
        """A gem without one of the versions is not built."""
        with tempfile.TemporaryDirectory() as directory:
            result = self.build(Path(directory), ["3.4.0", "4.0.0"], "3.3", "3.4", "4.0")
            assert result.returncode != 0
            assert "expected 3 extensions" in result.stderr


class VersionPinTests(unittest.TestCase):
    """Installation instructions name the version that is released."""

    def check(self, edits: dict[str, Callable[[str], str]], *arguments: str) -> tuple[int, str, dict[str, str]]:
        """Check a copy of the files after the edits. Returns the exit code, the output and the files."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            pins = {name for name, _ in version_pins.preview_pins(ROOT)}
            files = sorted({*version_pins.PATTERNS, *pins, "alef.toml", "platforms.toml", "Cargo.toml", "CHANGELOG.md"})
            for file in files:
                (root / file).parent.mkdir(parents=True, exist_ok=True)
                before = (ROOT / file).read_text(encoding="utf-8")
                after = edits.get(file, str)(before)
                assert file not in edits or after != before, f"the edit of {file} changed nothing"
                (root / file).write_text(after, encoding="utf-8")
            result = run("version_pins.py", f"--root={directory}", *arguments)
            contents = {file: (root / file).read_text(encoding="utf-8") for file in files}
        return result.returncode, result.stdout + result.stderr, contents

    def test_the_repository_is_current(self) -> None:
        """The committed files pass, and every file has a pin."""
        code, output, _ = self.check({})
        assert code == 0, output
        compared = re.search(r"compared (\d+) version pins in (\d+) files", output)
        assert compared
        assert int(compared[1]) >= int(compared[2]) > len(version_pins.PATTERNS)

    def test_a_stale_pin_in_any_file_fails(self) -> None:
        """Each pin of each file is changed on its own."""
        changed = 0
        places = [*version_pins.PATTERNS.items(), *version_pins.preview_pins(ROOT)]
        for file, pattern in places:
            for pin in pattern.finditer((ROOT / file).read_text(encoding="utf-8")):
                start, end = pin.span("version")
                old = "0.1.0" if pin["version"].count(".") > 1 else "0.1"
                code, output, _ = self.check({file: lambda text, s=start, e=end, o=old: text[:s] + o + text[e:]})
                assert code == 1
                assert f"{file}:" in output
                assert f"{old} must be" in output
                changed += 1
        assert changed >= len(places)

    def test_an_older_release_in_an_unknown_form_fails(self) -> None:
        """A pin the patterns do not know is found by its number; `--write` leaves it alone."""
        for arguments in ((), ("--write",)):
            code, output, _ = self.check({"README.md": lambda text: f"{text}\nVERSION 0.17.2\n"}, *arguments)
            assert code == 1
            assert "names the older release 0.17.2" in output

    def test_a_file_without_a_pin_fails(self) -> None:
        """Nothing compared is not a pass."""
        code, output, _ = self.check({"README.md": lambda text: re.sub(r"\d+\.\d+", "x", text)})
        assert code == 1
        assert "README.md: found no version pin" in output

    def test_write_sets_the_new_version_and_nothing_else(self) -> None:
        """A bump in Cargo.toml makes every file stale, and --write updates the pins."""
        current = changelog.workspace_version(ROOT)

        def bump(text: str) -> str:
            return text.replace(f'version = "{current}"', 'version = "9.8.0-rc.7"', 1)

        assert self.check({"Cargo.toml": bump})[0] == 1
        code, output, files = self.check({"Cargo.toml": bump}, "--write")
        assert code == 0, output
        assert '{:spikard, "~> 9.8"}' in files["README.md"]
        assert 'version = "9.8.0-rc.7"' in files[version_pins.GRADLE]
        for file in version_pins.PATTERNS:
            before = (ROOT / file).read_text(encoding="utf-8").splitlines()
            changed = [line for line in files[file].splitlines() if line not in before]
            assert changed
            assert all("9.8" in line for line in changed), changed

    def test_a_preview_crate_stays_below_1_0_and_every_requirement_follows(self) -> None:
        """Cargo refuses a path dependency whose requirement does not match the manifest of the crate."""
        current = changelog.workspace_version(ROOT)

        def bump(text: str) -> str:
            return text.replace(f'version = "{current}"', 'version = "1.2.3"', 1)

        code, output, files = self.check({"Cargo.toml": bump}, "--write")
        assert code == 0, output
        assert re.search(r'^version = "0\.102\.3"$', files["crates/spikard-graphql/Cargo.toml"], re.MULTILINE)
        workspace = tomllib.loads(files["Cargo.toml"])["workspace"]
        assert workspace["package"]["version"] == "1.2.3"
        assert workspace["dependencies"]["spikard-graphql"]["version"] == "0.102.3"
        assert workspace["dependencies"]["spikard-core"]["version"] == current
        required = {
            name: tomllib.loads(text)["dependencies"]["spikard-graphql"]["version"]
            for name, text in files.items()
            if name.endswith("/Cargo.toml") and name != "crates/spikard-graphql/Cargo.toml"
        }
        assert {"crates/spikard-ffi/Cargo.toml", "packages/ruby/ext/spikard_rb/native/Cargo.toml"} <= required.keys()
        assert set(required.values()) == {"0.102.3"}
        command = ["git", "-C", str(ROOT), "grep", "-lE", r"^spikard-graphql = .*version = ", "--", "*Cargo.toml"]
        listed = subprocess.run(command, capture_output=True, text=True, check=True).stdout.split()
        assert set(listed) == {*required, "Cargo.toml"}

    def test_only_spikard_pins_are_recognised(self) -> None:
        """Other numbers near the name are not pins."""
        for text in (
            "Spikard reads OpenAPI 3.1.0",
            "`pip install spikard` (Python 3.11)",
            "spikard: 127.0.0.1",
            "https://goldziher.github.io/spikard/migration/v0.15-to-v0.16/",
        ):
            assert not version_pins.PIN.search(text), text
        for text in (
            "@spikard/node@0.1.2",
            "spikard/packages/go@v0.1.2",
            "cargo install spikard-cli --version 0.1.2",
            'Include="Spikard" Version="0.1.2"',
            'spikard = { version = "0.1.2"',
            "spikard==0.1.2",
            "spikard/releases/download/v0.1.2/spikard-c-ffi-0.1.2-linux-x86_64.tar.gz",
        ):
            assert version_pins.PIN.search(text), text


class VersionSyncTests(unittest.TestCase):
    """`mise run version:sync` ends with an error when a step fails."""

    def sync(self, failing: str) -> tuple[int, str, list[str]]:
        """Run the task with a `cargo` and a `mise` that fail when their arguments contain a text. Returns their calls."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "repository"
            tools = Path(directory) / "tools"
            tools.mkdir()
            for lock in ("Cargo.lock", "packages/dart/rust/Cargo.lock", "test_apps/rust/Cargo.lock"):
                (root / lock).parent.mkdir(parents=True, exist_ok=True)
                (root / lock).touch()
            for arguments in (["init", "--quiet"], ["add", "."]):
                command = ["git", "-C", str(root), *arguments]
                subprocess.run(command, check=True)
            log = Path(directory) / "log"
            log.touch()
            tool = f"""#!/bin/sh
echo "$*" >> '{log}'
case "$*" in *"$FAILING"*) echo "tool failed" >&2; exit 101;; esac
"""
            for name, script in (("cargo", tool), ("mise", tool), ("python3", "#!/bin/sh\n")):
                (tools / name).write_text(script, encoding="utf-8")
                (tools / name).chmod(0o755)
            environment = {**os.environ, "PATH": f"{tools}{os.pathsep}{os.environ['PATH']}", "FAILING": failing}
            command = ["bash", str(ROOT / "mise-tasks/version/sync.sh")]
            result = subprocess.run(command, cwd=root, env=environment, capture_output=True, text=True, check=False)
            return result.returncode, result.stdout + result.stderr, log.read_text(encoding="utf-8").splitlines()

    def test_every_lockfile_of_the_repository_is_updated(self) -> None:
        """The published-package app is left out: it needs the version from crates.io."""
        code, output, calls = self.sync("nothing fails")
        assert code == 0, output
        assert "updated 2 lockfiles" in output
        assert [call for call in calls if call.startswith("update")] == [
            "update --manifest-path Cargo.toml --workspace",
            "update --manifest-path packages/dart/rust/Cargo.toml --workspace",
        ]

    def test_a_failing_step_fails_the_task(self) -> None:
        """The error is shown, and no later step hides it."""
        steps = (
            "sync-versions",
            "all --clean",
            "run alef:replace",
            "build -p spikard-ffi",
            "build --manifest-path packages/dart",
            "update --manifest-path Cargo.toml",
            "update --manifest-path packages/dart",
        )
        for step in steps:
            code, output, calls = self.sync(step)
            assert code == 101, step
            assert "tool failed" in output
            assert step in calls[-1]


if __name__ == "__main__":
    unittest.main()
