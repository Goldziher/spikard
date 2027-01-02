"""Tests for the release rehearsal."""

from __future__ import annotations

import io
import json
import os
import shutil
import sys
import tarfile
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))

import github  # noqa: E402
import platforms  # noqa: E402
import rehearsal  # noqa: E402
import release_manifest  # noqa: E402

VERSION = "0.9.0"
MATRIX = platforms.load(ROOT)
COMMIT = "a" * 40


class RehearsalTests(unittest.TestCase):
    """Every registry is rehearsed or named as not rehearsed, and a shortfall fails."""

    def setUp(self) -> None:
        """A directory for the files of a test."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.commands: list[tuple[str, ...]] = []

    def run_script(self, *arguments: str, runs: list[dict] | None = None, **environment: str) -> tuple[int, str]:
        """Run a command. `runs` are the states of the started run, one for each time it is read."""
        states = list(runs or [])

        def gh(*command: str) -> bytes:
            self.commands.append(command)
            return json.dumps([states.pop(0)] if states else []).encode() if command[:2] == ("run", "list") else b""

        output = io.StringIO()
        defaults = {
            "GH_REPO": "o/r",
            "GITHUB_OUTPUT": str(self.root / "output"),
            "GITHUB_REF_NAME": "main",
            "GITHUB_SHA": COMMIT,
            "GITHUB_STEP_SUMMARY": str(self.root / "summary"),
        }
        with (
            mock.patch.object(github, "gh", side_effect=gh),
            mock.patch.object(rehearsal.time, "sleep"),
            mock.patch.dict(os.environ, {**defaults, **environment}),
            redirect_stdout(output),
            redirect_stderr(output),
        ):
            code = rehearsal.main(list(arguments))
        return code, output.getvalue()

    def write_artifacts(self) -> Path:
        """One file for each file a release expects."""
        root = self.root / "artifacts"
        for index, entry in enumerate(release_manifest.expected_files(MATRIX, VERSION)):
            name = entry.pattern.replace("*", "x")
            path = root / (name if name.startswith("release-") else f"release-{index}/{name}")
            if name.startswith("lib/src/native"):
                path = root / release_manifest.DART_ARTIFACT / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(name, encoding="utf-8")
        return root

    def test_the_plan_names_every_registry(self) -> None:
        """The modes are in the summary, and a registry without an entry fails."""
        assert self.run_script("plan")[0] == 0
        text = (self.root / "summary").read_text(encoding="utf-8")
        for key in MATRIX.registries:
            assert f"| {key} | {rehearsal.REHEARSALS[key].mode} |" in text
        with mock.patch.object(rehearsal, "REHEARSALS", {**rehearsal.REHEARSALS, "other": None}):
            code, output = self.run_script("plan")
        assert code == 1
        assert "disagree about other" in output

    def test_every_registry_is_staged_locally_or_dry_run(self) -> None:
        """Homebrew has no staging registry, so its formula is written into an empty tap and parsed."""
        assert {entry.mode for entry in rehearsal.REHEARSALS.values()} == {rehearsal.LOCAL, rehearsal.DRY_RUN}
        assert rehearsal.REHEARSALS["homebrew"].mode == rehearsal.DRY_RUN
        workflow = (ROOT / ".github/workflows/release-rehearsal.yaml").read_text(encoding="utf-8")
        job = workflow.split("\n  dry-run-homebrew:\n")[1].split("\n  report:\n")[0]
        assert "bash scripts/publish/update-homebrew-formula.sh" in job
        assert 'ruby -c "$TAP_DIR/Formula/spikard.rb"' in job
        assert "repository:" not in job

    def state(self, status: str, conclusion: str = "", title: str = "Publish main (id-1)", sha: str = COMMIT) -> dict:
        """A run of publish.yaml."""
        return {
            "databaseId": 7,
            "status": status,
            "conclusion": conclusion,
            "displayTitle": title,
            "headSha": sha,
        }

    def test_build_waits_for_its_own_run(self) -> None:
        """It starts the workflow once and writes the run and the versions."""
        states = [self.state("completed", "success", "Publish main (id-2)"), self.state("queued")]
        code, output = self.run_script("build", "id-1", runs=[*states, self.state("completed", "success")])
        assert code == 0, output
        started = [command for command in self.commands if command[0] == "workflow"]
        assert started == [("workflow", "run", "publish.yaml", "--ref", "main", "-f", "rehearsal_id=id-1")]
        lines = dict(line.split("=", 1) for line in (self.root / "output").read_text(encoding="utf-8").splitlines())
        assert lines["run_id"] == "7"
        assert "python" in json.loads(lines["versions"])

    def test_a_failed_missing_or_moved_run_fails(self) -> None:
        """Nothing is installed from a run that did not pass, or from another commit."""
        for states, message in (
            ([self.state("completed", "failure")], "ended with failure"),
            ([], "no run of publish.yaml has the identifier id-1"),
            ([self.state("completed", "success", sha="b" * 40)], "main moved"),
        ):
            code, output = self.run_script("build", "id-1", runs=states)
            assert code == 1
            assert message in output, output
        assert not (self.root / "output").exists()

    def test_the_files_of_each_registry_are_counted(self) -> None:
        """Removing one file of any registry fails, and names the registry."""
        artifacts = self.write_artifacts()
        arguments = ("count", f"--version={VERSION}", f"--artifacts={artifacts}")
        code, output = self.run_script(*arguments)
        assert code == 0, output
        assert "| npm | 8 | 8 |" in output
        assert "| npm-cli | " in output
        expected = rehearsal.expected_counts(VERSION)
        for registry, patterns in expected.items():
            files = [path for path in artifacts.rglob("*") if path.is_file()]
            path = next(
                path
                for path in files
                if release_manifest.matches(path.relative_to(artifacts).as_posix(), patterns[0].replace("*", "x"))
            )
            content = path.read_text(encoding="utf-8")
            path.unlink()
            code, output = self.run_script(*arguments)
            assert code == 1
            assert f"{registry} has {len(patterns) - 1} of {len(patterns)} files" in output, output
            path.write_text(content, encoding="utf-8")
        assert len(expected) == 15

    def test_a_maven_repository_without_a_file_fails(self) -> None:
        """The jar and the POM must be there."""
        directory = self.root / f"dev/spikard/spikard/{VERSION}"
        directory.mkdir(parents=True)
        (directory / f"spikard-{VERSION}.jar").touch()
        arguments = ("count-maven", f"--version={VERSION}", f"--repository={self.root}", "maven-java")
        code, output = self.run_script(*arguments)
        assert code == 1
        assert f"has no spikard-{VERSION}.pom" in output
        (directory / f"spikard-{VERSION}.pom").touch()
        assert self.run_script(*arguments)[0] == 0

    def test_every_file_is_verified(self) -> None:
        """One attestation for each file except the Swift bundle, and a missing file fails."""
        artifacts = self.write_artifacts()
        arguments = ("attestations", f"--version={VERSION}", f"--commit={COMMIT}", str(artifacts))
        code, output = self.run_script(*arguments)
        assert code == 0, output
        assert len(self.commands) == len(release_manifest.expected_files(MATRIX, VERSION)) - 1
        assert all(command[-1] == COMMIT for command in self.commands)
        next(artifacts.rglob("*.whl")).unlink()
        code, output = self.run_script(*arguments)
        assert code == 1
        assert "was not built" in output

    def test_the_crates_replace_crates_io(self) -> None:
        """The output is a Cargo configuration, and a missing crate fails."""
        crates = MATRIX.registries["crates"].packages
        for crate in crates:
            with tarfile.open(self.root / f"{crate}-{VERSION}.crate", "w:gz") as archive:
                archive.addfile(tarfile.TarInfo(f"{crate}-{VERSION}/Cargo.toml"))
        code, output = self.run_script("crates", str(self.root))
        assert code == 0, output
        patches = tomllib.loads(output)["patch"]["crates-io"]
        assert patches.keys() == set(crates)
        assert all((Path(patch["path"]) / "Cargo.toml").is_file() for patch in patches.values())
        (self.root / f"{crates[0]}-{VERSION}.crate").unlink()
        code, output = self.run_script("crates", str(self.root))
        assert code == 1
        assert f"holds 0 archives of {crates[0]}" in output

    def test_crates_below_a_cargo_workspace_are_refused(self) -> None:
        """`cargo install --path` fails there, so the workflow unpacks and installs outside the checkout."""
        crates = self.root / "dist/crates"
        crates.mkdir(parents=True)
        (self.root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
        code, output = self.run_script("crates", str(crates))
        assert code == 1
        assert "unpack the crates outside the checkout" in output
        action = (ROOT / ".github/actions/staged-packages/action.yml").read_text(encoding="utf-8")
        workflow = (ROOT / ".github/workflows/release-rehearsal.yaml").read_text(encoding="utf-8")
        assert "path: ${{ runner.temp }}/crates\n" in action
        assert 'rehearsal.py crates "$RUNNER_TEMP/crates"' in action
        assert 'cargo install --path "$RUNNER_TEMP/crates/spikard-cli-$VERSION"' in workflow
        assert 'grep --fixed-strings "$RUNNER_TEMP/crates"' in workflow
        assert "dist/crates" not in action + workflow

    def test_the_pnpm_settings_of_the_test_apps_apply(self) -> None:
        """--ignore-workspace skips pnpm-workspace.yaml, which exempts our packages from the minimum release age."""
        for app in ("node", "wasm"):
            settings = (ROOT / f"test_apps/{app}/pnpm-workspace.yaml").read_text(encoding="utf-8")
            assert "minimumReleaseAgeExclude:" in settings
        for name, command in (
            (".github/workflows/release-rehearsal.yaml", "pnpm install --no-frozen-lockfile"),
            ("scripts/ci/release/published_suite.py", '"pnpm", "install", "--no-frozen-lockfile"'),
            ("mise.toml", "pnpm install --no-frozen-lockfile"),
        ):
            text = (ROOT / name).read_text(encoding="utf-8")
            assert text.count(command) == 2, name
            assert "pnpm install --ignore-workspace" not in text, name
            assert '"--ignore-workspace"' not in text, name

    def test_the_swift_manifests_use_local_files(self) -> None:
        """Neither manifest keeps a URL, and a second run fails."""
        checkout = self.root / "spikard"
        manifests = [checkout / "Package.swift", checkout / "test_apps/swift_e2e/Package.swift"]
        for manifest in manifests:
            manifest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / manifest.relative_to(checkout), manifest)
        rehearsal.use_local_swift_package(checkout)
        package, app = (manifest.read_text(encoding="utf-8") for manifest in manifests)
        assert 'path: "Spikard-rs.artifactbundle"' in package
        assert "checksum:" not in package
        assert '.package(path: "../..")' in app
        with mock.patch.object(platforms, "ROOT", checkout):
            assert "found 0" in self.run_script("swift")[1]

    def test_the_report_fails_unless_every_job_succeeded(self) -> None:
        """A skipped or missing job is not a pass."""
        jobs = {entry.job for entry in rehearsal.REHEARSALS.values()} | {"build", "artifacts"}
        results = {name: {"result": "success"} for name in jobs}
        assert self.run_script("report", NEEDS=json.dumps(results))[0] == 0
        for result in ("failure", "skipped", "cancelled"):
            needs = json.dumps({**results, "install-zig": {"result": result}})
            code, output = self.run_script("report", NEEDS=needs)
            assert code == 1
            assert f"install-zig ({result})" in output
        assert f"failed=install-zig ({result})" in (self.root / "output").read_text(encoding="utf-8")
        del results["install-go"]
        code, output = self.run_script("report", NEEDS=json.dumps(results))
        assert code == 1
        assert "does not wait for install-go" in output


if __name__ == "__main__":
    unittest.main()
