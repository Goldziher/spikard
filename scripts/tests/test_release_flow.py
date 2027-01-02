"""Tests for the release stages: the plan, the artifact gate, the Swift bundle, the refs and the workflow policy."""

from __future__ import annotations

import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import unittest
import zipfile
from collections.abc import Callable
from pathlib import Path
from typing import Any
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts/ci/release"
sys.path.insert(0, str(SCRIPTS))

import changelog  # noqa: E402
import check_release_flow  # noqa: E402
import elixir_checksums  # noqa: E402
import github  # noqa: E402
import platforms  # noqa: E402
import release_manifest  # noqa: E402
import release_plan  # noqa: E402
import swift_bundle  # noqa: E402
import tag_protection  # noqa: E402
import tier_versions  # noqa: E402

VERSION = "1.2.3-rc.4"
CHECKSUM = hashlib.sha256(b"bundle").hexdigest()
MATRIX = platforms.load(ROOT)
WORKFLOWS = ROOT / ".github/workflows"
PUBLISH = WORKFLOWS / check_release_flow.PUBLISH
NOTES = f"# Changelog\n\n## [{VERSION}] - 2026-01-02\n\n### Fixed\n\n- A bug.\n"


def git(root: Path, *arguments: str) -> str:
    """Run git in a test repository, away from the user's settings."""
    identity = ["-c", "user.name=test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"]
    environment = {**os.environ, "GIT_CONFIG_GLOBAL": "/dev/null"}
    command = ["git", "-C", str(root), *identity, *arguments]
    return subprocess.run(command, capture_output=True, text=True, check=True, env=environment).stdout.strip()


def commit(root: Path, files: dict[str, str], message: str = "change") -> str:
    """Write files, commit them and return the commit."""
    if not (root / ".git").exists():
        git(root, "init", "--quiet", "--initial-branch=main")
    for name, text in files.items():
        (root / name).parent.mkdir(parents=True, exist_ok=True)
        (root / name).write_text(text, encoding="utf-8")
    git(root, "add", "--all")
    git(root, "commit", "--quiet", "--no-verify", "--message", message)
    return git(root, "rev-parse", "HEAD")


def runs_gradle(job: dict[str, Any]) -> bool:
    """Whether a step or a matrix build command of the job runs Gradle."""
    steps = job.get("steps", [])
    matrix = job.get("strategy", {}).get("matrix", {})
    entries = matrix.get("include", []) if isinstance(matrix, dict) else []
    commands = [step.get("run", "") for step in steps] + [entry.get("build", "") for entry in entries]
    return any("/publish-maven-gradle@" in step.get("uses", "") for step in steps) or any(
        re.search(r"(?m)(^\s*|&& )(gradle|\./gradlew) ", command) for command in commands
    )


def installs_gradle(job: dict[str, Any]) -> bool:
    return any("/setup-gradle@" in step.get("uses", "") for step in job.get("steps", []))


class ReleaseFlowTests(unittest.TestCase):
    """Nothing is published unless every build succeeded, and jobs hold only what they need."""

    def check(self, edit: Callable[[str], str], file: str = check_release_flow.PUBLISH) -> tuple[int, str]:
        """Check a copy of the publish workflows in which one is edited."""
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / ".github/workflows"
            target.mkdir(parents=True)
            others = (check_release_flow.REHEARSAL, check_release_flow.PLUGINS)
            for source in (*WORKFLOWS.glob("publish*.yaml"), *(WORKFLOWS / name for name in others)):
                shutil.copy(source, target)
            before = (target / file).read_text(encoding="utf-8")
            after = edit(before)
            assert after != before, "the edit changed nothing"
            (target / file).write_text(after, encoding="utf-8")
            command = [sys.executable, str(SCRIPTS / "check_release_flow.py"), directory]
            result = subprocess.run(command, capture_output=True, text=True, check=False)
        return result.returncode, result.stderr

    def assert_rejects(self, old: str, new: str, message: str, file: str = check_release_flow.PUBLISH) -> None:
        """Replacing the text makes the check fail with the message."""
        code, errors = self.check(lambda text: text.replace(old, new, 1), file)
        assert code == 1
        assert message in errors, errors

    def test_the_committed_workflows_pass(self) -> None:
        """The counts are printed and not zero."""
        command = [sys.executable, str(SCRIPTS / "check_release_flow.py")]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        assert (result.returncode, result.stderr) == (0, "")
        assert "examined 0 jobs" not in result.stdout

    def test_a_rehearsal_with_any_failing_job_publishes_nothing(self) -> None:
        """Both events, for every job before the gate and the gate itself."""
        jobs = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]
        publishing = {name for name, job in jobs.items() if check_release_flow.changes_something(job)}
        builds = check_release_flow.ancestors(jobs, check_release_flow.GATE)
        assert {"publish-crates", "publish-node", "tag-go-module", "github-release", "swift-branch"} <= publishing
        assert {binding.build_job for binding in MATRIX.bindings.values()} <= builds
        for event in ("workflow_dispatch", "push"):
            for failing in builds | {check_release_flow.GATE}:
                with self.subTest(event=event, failing=failing):
                    assert not publishing & check_release_flow.jobs_that_run(jobs, event, failing)
        assert publishing <= check_release_flow.jobs_that_run(jobs, "push")

    def test_the_rehearsal_can_force_a_failure(self) -> None:
        """The input fails a job that the gate needs."""
        workflow = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))
        forced = [name for name, job in workflow["jobs"].items() if "inputs.fail_build" in str(job)]
        assert forced == ["build-wasm"]
        assert "fail_build" in workflow[True]["workflow_dispatch"]["inputs"]
        assert "build-wasm" in check_release_flow.needs_of(workflow["jobs"][check_release_flow.GATE])

    def test_a_build_outside_the_gate_fails(self) -> None:
        """A build job the gate does not wait for could fail without stopping the release."""
        self.assert_rejects("      - build-php\n", "", "job build-php is neither before nor after gate")

    def test_a_homebrew_job_that_runs_for_a_candidate_fails(self) -> None:
        """The tap has one formula, so a candidate in it reaches every user."""
        jobs = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]
        names = [name for name, job in jobs.items() if job.get("if") == check_release_flow.STABLE_ONLY]
        assert names == ["publish-homebrew-formula", "homebrew-bottles", "publish-homebrew-bottles"]
        for name in names:
            with self.subTest(job=name):

                def edit(text: str, name: str = name) -> str:
                    before, job, after = text.partition(f"\n  {name}:\n")
                    return before + job + after.replace(check_release_flow.STABLE_ONLY, check_release_flow.PUSH_ONLY, 1)

                code, errors = self.check(edit)
                assert code == 1
                assert f"job {name} gives Homebrew users a release candidate" in errors

    def test_a_candidate_installs_the_cli_from_every_channel_but_homebrew(self) -> None:
        """A candidate skips the bottles, which must not skip the other channels."""
        job = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]["verify-cli"]
        assert job["if"] == "${{ !cancelled() && needs.github-release.result == 'success' }}"
        assert job["with"]["homebrew"] == "${{ needs.prepare.outputs.prerelease == 'false' }}"
        channels = yaml.safe_load((WORKFLOWS / "cli-distribution.yaml").read_text(encoding="utf-8"))["jobs"]
        conditions = {name: channel["if"] for name, channel in channels.items() if "if" in channel}
        assert conditions == {"homebrew": "${{ inputs.homebrew }}"}
        included = channels["install"]["strategy"]["matrix"]["include"]
        assert [entry["channel"] for entry in included] == ["the release archive", "npm", "the plugin launcher"]

    def test_a_publish_job_that_ignores_failures_fails(self) -> None:
        """`!cancelled()` turns off the default that skips a job after a failure."""
        self.assert_rejects(
            "    needs: [prepare, gate]\n    if: ${{ github.event_name == 'push' }}",
            "    needs: [prepare, gate]\n    if: ${{ !cancelled() && github.event_name == 'push' }}",
            "job publish-crates runs although build-php failed",
        )

    def test_a_publish_job_in_a_rehearsal_fails(self) -> None:
        """Every publish job has the event condition."""
        self.assert_rejects(
            "    needs: [prepare, gate]\n    if: ${{ github.event_name == 'push' }}\n",
            "    needs: [prepare, gate]\n",
            "job publish-crates runs in a rehearsal",
        )

    def test_a_release_before_the_verification_fails(self) -> None:
        """The announcement waits for every registry."""
        self.assert_rejects(
            "[prepare, gate, verify-registries, verify-release-dependent]",
            "[prepare, gate, verify-registries]",
            "github-release does not wait for verify-release-dependent",
        )

    def test_a_publish_job_that_nothing_verifies_fails(self) -> None:
        """A registry job outside the verification could fail after the release."""
        self.assert_rejects(
            "      - publish-pypi\n", "", "publish-pypi publishes a registry that github-release does not wait for"
        )

    def test_broad_or_missing_permissions_fail(self) -> None:
        """In every publish workflow, not only in publish.yaml."""
        for file in ("publish.yaml", "publish-prepare.yaml", "publish-pubdev.yaml", check_release_flow.PLUGINS):
            with self.subTest(file=file):
                message = "the workflow level must have"
                self.assert_rejects("\npermissions: {}\n", "\npermissions:\n  contents: write\n", message, file)
        self.assert_rejects("    permissions:\n      contents: read\n", "", "job build-python declares no permissions")

    def test_a_secret_outside_the_environment_fails(self) -> None:
        """Reviewers approve every job that holds a credential."""
        self.assert_rejects("    environment: release\n", "", "job publish-crates can publish or write outside")

    def test_a_plugin_job_outside_its_environments_fails(self) -> None:
        """The jobs that write to the release and to the registries."""
        plugins = check_release_flow.PLUGINS
        for old, job in (
            ("    environment: plugins\n    permissions:\n      attestations", "attach-archive"),
            ("    environment: plugins\n    permissions:\n      contents: read", "publish-plugin-opencode"),
            ("    environment: pypi\n    permissions:", "publish-plugin-hermes"),
        ):
            with self.subTest(job=job):
                new = old.partition("\n")[2]
                message = f"job {job} can publish or write outside the plugins or pypi environment"
                self.assert_rejects(old, new, message, plugins)

    def test_the_runbook_names_every_secret_of_the_publish_workflows(self) -> None:
        """A long-lived token without an entry has no owner and no rotation date."""
        files = [*WORKFLOWS.glob("publish*.yaml"), WORKFLOWS / check_release_flow.PLUGINS]
        used = {name for file in files for name in check_release_flow.SECRET.findall(file.read_text(encoding="utf-8"))}
        assert used
        runbook = (ROOT / "docs/contributing/releasing.md").read_text(encoding="utf-8")
        assert [name for name in sorted(used) if f"`{name.removeprefix('secrets.')}`" not in runbook] == []

    def test_a_write_outside_the_environment_fails(self) -> None:
        """A write permission without a secret is enough to publish."""
        jobs = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]
        writing = [name for name, job in jobs.items() if job["permissions"].get("contents") == "write"]
        assert writing == ["tag-go-module", "github-release", "swift-branch", "homebrew-bottles"]
        for name in writing:
            with self.subTest(job=name):

                def edit(text: str, name: str = name) -> str:
                    before, job, after = text.partition(f"\n  {name}:\n")
                    return before + job + after.replace("    environment: release\n", "", 1)

                code, errors = self.check(edit)
                assert code == 1
                assert f"job {name} can publish or write outside" in errors

    def test_a_release_artifact_uploaded_by_another_action_fails(self) -> None:
        """The retention inside that action is not visible, and was 7 days for the wheels."""
        self.assert_rejects(
            '          upload-artifact: "false"\n',
            "          artifact-name: release-python-${{ matrix.target }}\n",
            "job build-python lets xberg-io/actions/build-python-wheels",
        )

    def test_a_moved_tag_fails(self) -> None:
        """Every way the old workflow moved a tag, and the usual others."""
        for command in ('git tag -f "$TAG"', "git push origin -f HEAD", "git push --force", "git tag -d v1"):
            with self.subTest(command=command):
                code, errors = self.check(lambda text, line=command: f"{text}\n# {line}\n")
                assert code == 1
                assert "a published ref is never moved" in errors

    def test_a_published_release_as_trigger_fails(self) -> None:
        """The release is the last step, so it cannot be the first."""
        self.assert_rejects("  workflow_dispatch:\n", "  release:\n  workflow_dispatch:\n", "starts on")

    def test_an_artifact_the_gate_did_not_see_fails(self) -> None:
        """Publishing reads release-* only, and every artifact outlives a re-run."""
        old = "          pattern: release-gems-*\n          path: dist/gems"
        self.assert_rejects(old, old.replace("release-gems", "gems"), "publishes gems-* that the gate did not examine")
        self.assert_rejects("retention-days: 30", "retention-days: 7", "keeps an artifact for less than 30 days")

    def test_a_rehearsal_that_could_publish_fails(self) -> None:
        """No secret, environment, extra permission or called workflow."""
        permissions = "    permissions:\n      actions: read\n      contents: read\n"
        build = "    permissions:\n      actions: write\n"
        for old, new, message in (
            ("${{ github.token }}", "${{ secrets.NPM_TOKEN }}", "names a secret"),
            (permissions, f"{permissions}      id-token: write\n", "can write id-token"),
            (permissions, f"{permissions}      packages: write\n", "can write packages"),
            (permissions, "", "declares no permissions"),
            (build, f"    environment: release\n{build}", "job build has `environment`"),
            ("permissions: {}", "permissions:\n  contents: write", "must have `permissions: {}`"),
            ("  schedule:\n", "  push:\n", "must start on schedule and workflow_dispatch only"),
            ("      - install-zig\n", "", "the report does not wait for install-zig"),
            ("  install-go:\n", "  other:\n", "has no job install-go"),
        ):
            with self.subTest(message=message):
                self.assert_rejects(old, new, message, check_release_flow.REHEARSAL)

    def test_a_download_that_no_job_uploads_fails(self) -> None:
        """download-artifact accepts a pattern without a match, so the job would run on nothing."""
        for old, new, file in (
            ("pattern: release-gems-*", "pattern: release-ruby-*", check_release_flow.PUBLISH),
            ('"release-gems-*"', '"release-ruby-*"', check_release_flow.REHEARSAL),
            ('"release-php-linux-x86_64-php8.4"', '"release-php8.4-linux"', check_release_flow.REHEARSAL),
            ("name: release-dart", "name: release-pub", "publish-pubdev.yaml"),
            ("name: plugin-archive\n          path: |", "name: plugins\n          path: |", check_release_flow.PLUGINS),
            ("name: plugin-archive\n          path: dist", "name: release-npm\n", check_release_flow.PLUGINS),
        ):
            with self.subTest(new=new, file=file):
                self.assert_rejects(old, new, ", which no job uploads", file)

    def test_patterns_overlap_when_one_name_fits_both(self) -> None:
        """An expression in the name of an upload stands for any text."""
        for first, second, expected in (
            ("release-hex", "release-hex", True),
            ("release-hex", "release-hex-docs", False),
            ("release-elixir-linux-*", "release-elixir-*-nif-*", True),
            ("release-npm*", "release-npm", True),
            ("release-ruby-*", "release-gems-*", False),
        ):
            with self.subTest(first=first, second=second):
                assert check_release_flow.overlap(first, second) is expected
                assert check_release_flow.overlap(second, first) is expected

    def test_every_job_that_runs_gradle_installs_the_gradle_of_mise(self) -> None:
        """A job without setup-gradle runs the gradle of the runner image, which no test has run."""
        jobs = {
            f"{file.name}: {name}": job
            for file in sorted(WORKFLOWS.glob("*.y*ml"))
            for name, job in yaml.safe_load(file.read_text(encoding="utf-8"))["jobs"].items()
        }

        assert "codeql.yml: analyze-bindings" in [name for name, job in jobs.items() if runs_gradle(job)]
        assert [name for name, job in jobs.items() if runs_gradle(job) and not installs_gradle(job)] == []

    def test_a_gradle_command_of_a_matrix_needs_setup_gradle(self) -> None:
        """The CodeQL job takes its build command from the matrix."""
        job = {"strategy": {"matrix": {"include": [{"build": "cd packages/java\ngradle build"}]}}}

        assert runs_gradle(job)
        assert not installs_gradle(job)

    def test_the_gems_are_published_with_the_ruby_of_mise(self) -> None:
        """The job has no checkout, so it cannot read the version from mise.toml."""
        jobs = yaml.safe_load((WORKFLOWS / check_release_flow.PUBLISH).read_text(encoding="utf-8"))["jobs"]
        steps = jobs["publish-rubygems"]["steps"]
        assert not any("actions/checkout@" in step.get("uses", "") for step in steps)
        ruby = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tools"]["ruby"]
        assert [step["with"]["tools"] for step in steps if "setup-mise@" in step.get("uses", "")] == [f"ruby={ruby}"]

    def test_an_empty_directory_fails(self) -> None:
        """A moved workflow is not a pass."""
        with tempfile.TemporaryDirectory() as directory:
            command = [sys.executable, str(SCRIPTS / "check_release_flow.py"), directory]
            assert subprocess.run(command, capture_output=True, check=False).returncode == 1


class ReleasePlanTests(unittest.TestCase):
    """A tag is released only from main, with the right version and green checks."""

    def runs(self, **changed: str) -> list[dict]:
        """A successful run of each required check, with some conclusions replaced; `missing` leaves one out."""
        conclusions = {name: changed.get(name.split("(")[1].rstrip(")"), "success") for name in self.names}
        return [
            {"id": 1, "name": name, "status": "in_progress" if value == "pending" else "completed", "conclusion": value}
            for name, value in conclusions.items()
            if value != "missing"
        ]

    names = release_plan.REQUIRED_CHECKS

    def refusal(self, read: Callable[[], list[dict]], wait_seconds: float = 0) -> str:
        """Why the checks refuse the commit, or an empty string."""
        try:
            release_plan.wait_for_checks(read, wait_seconds)
        except release_plan.PlanError as error:
            return str(error)
        return ""

    def test_the_required_checks_are_the_aggregate_jobs(self) -> None:
        """A renamed or new ci-ok job must be added here."""
        workflows = [yaml.safe_load(file.read_text(encoding="utf-8")) for file in WORKFLOWS.glob("*.yaml")]
        found = {workflow["jobs"]["ci-ok"]["name"] for workflow in workflows if "ci-ok" in workflow["jobs"]}
        assert found == {*release_plan.REQUIRED_CHECKS, *release_plan.TRIAL_CHECKS}

    def test_green_checks_pass(self) -> None:
        """All of them succeeded."""
        assert self.refusal(self.runs) == ""

    def test_a_red_missing_or_unfinished_check_refuses(self) -> None:
        """Each names the check; a failure is not waited for."""
        for state in ("failure", "cancelled", "skipped", "missing", "pending"):
            with self.subTest(state=state):
                assert "ci-ok (rust)" in self.refusal(lambda state=state: self.runs(rust=state))
        assert "re-run it on this commit" in self.refusal(lambda: self.runs(rust="cancelled"))
        assert "re-run" not in self.refusal(lambda: self.runs(rust="failure"))
        with mock.patch.object(release_plan.time, "sleep") as sleep:
            assert self.refusal(lambda: self.runs(rust="failure"), 3600)
        sleep.assert_not_called()

    def test_waits_for_a_running_check(self) -> None:
        """CI may still run when the tag is pushed."""
        answers = [self.runs(rust="pending"), self.runs()]
        with mock.patch.object(release_plan.time, "sleep") as sleep:
            assert self.refusal(lambda: answers.pop(0), 3600) == ""
        sleep.assert_called_once_with(release_plan.POLL_SECONDS)

    def test_the_newest_run_of_a_check_counts(self) -> None:
        """A re-run replaces the failure, and a later failure replaces the success."""
        name = self.names[0]
        old = {"id": 1, "name": name, "status": "completed", "conclusion": "failure"}
        new = {"id": 2, "name": name, "status": "completed", "conclusion": "success"}
        assert release_plan.check_states([new, old])[name] == "success"

    def plan(self, root: Path, unprotected: tuple[str, ...] = (), **environment: str) -> tuple[int, str, str]:
        """Run the script with the checks replaced by green ones, and the ruleset by one that lacks some rules."""
        output = root / "output"
        values = {"GITHUB_OUTPUT": str(output), "GITHUB_REPOSITORY": "a/b", **environment}
        with (
            mock.patch.dict(os.environ, values),
            mock.patch.object(release_plan, "fetch_check_runs", return_value=self.runs()),
            mock.patch.object(tag_protection, "missing_rules", return_value=list(unprotected)),
            mock.patch.object(sys, "stderr", new_callable=io.StringIO) as errors,
        ):
            code = release_plan.main([str(root), "--wait-minutes=0"])
        return code, output.read_text(encoding="utf-8") if output.exists() else "", errors.getvalue()

    def test_the_tag_must_match_the_version_and_be_on_main(self) -> None:
        """A wrong tag or an unmerged commit is refused before anything is built."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            merged = commit(
                root, {"Cargo.toml": f'[workspace.package]\nversion = "{VERSION}"\n', "CHANGELOG.md": NOTES}
            )
            git(root, "update-ref", "refs/remotes/origin/main", merged)
            tag = f"refs/tags/v{VERSION}"
            push = {"GITHUB_EVENT_NAME": "push", "GITHUB_SHA": merged}

            code, _, errors = self.plan(root, GITHUB_REF="refs/tags/v1.2.3", **push)
            assert code == 1
            assert "does not match the version in Cargo.toml" in errors

            unmerged = commit(root, {"other": "x"})
            code, _, errors = self.plan(root, GITHUB_REF=tag, **{**push, "GITHUB_SHA": unmerged})
            assert code == 1
            assert "is not on origin/main" in errors

            code, output, errors = self.plan(root, ("update of refs/tags/v*",), GITHUB_REF=tag, **push)
            assert (code, output) == (1, "")
            assert "no tag ruleset forbids the update of refs/tags/v*" in errors

            code, output, errors = self.plan(root, GITHUB_REF=tag, **push)
            assert (code, errors) == (0, "")
            lines = dict(line.split("=", 1) for line in output.splitlines())
            versions = json.loads(lines.pop("versions"))
            tags = {"npm_tag": "next", "npm_tag_wasm": "next"}
            crate = {"preview_version": platforms.preview_version(VERSION)}
            assert lines == {"version": VERSION, "tag": f"v{VERSION}", **crate, **tags, "prerelease": "true"}
            assert versions == dict.fromkeys(tier_versions.LANGUAGES, VERSION)

    def test_a_rehearsal_needs_no_tag(self) -> None:
        """It runs on any branch, with the version in Cargo.toml."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n', encoding="utf-8")
            (root / "CHANGELOG.md").write_text(NOTES.replace(VERSION, "1.2.3"), encoding="utf-8")
            table = dict.fromkeys(tier_versions.LANGUAGES, 1) | {"go": 2, "wasm": 3}
            tiers = (f"[crates.readme.languages.{key}]\ntier = {tier}\n" for key, tier in table.items())
            (root / "alef.toml").write_text("".join(tiers), encoding="utf-8")
            code, output, _ = self.plan(root, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF="refs/heads/x")
            assert code == 0
            assert "npm_tag=latest\nnpm_tag_wasm=next\nprerelease=false\n" in output
            assert '"go": "1.2.3-rc.100"' in output
            assert '"python": "1.2.3"' in output

    def test_an_empty_changelog_section_stops_the_plan(self) -> None:
        """Every build job needs the prepare job, so a release without notes builds nothing."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{VERSION}"\n', encoding="utf-8")
            (root / "CHANGELOG.md").write_text(f"## [{VERSION}] - 2026-01-02\n\n### Fixed\n", encoding="utf-8")
            code, output, errors = self.plan(root, GITHUB_EVENT_NAME="workflow_dispatch", GITHUB_REF="refs/heads/x")
            assert (code, output) == (1, "")
            assert f"the section of {VERSION} in CHANGELOG.md is empty" in errors
        jobs = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]
        assert any("release_plan.py" in step.get("run", "") for step in jobs["prepare"]["steps"])
        assert [name for name, job in jobs.items() if name != "prepare" and "needs" not in job] == []


class TagProtectionTests(unittest.TestCase):
    """GitHub refuses to move and to delete the tags of a release."""

    ruleset = json.loads(tag_protection.RULESET.read_text(encoding="utf-8"))

    def missing(self, *rulesets: dict) -> list[str]:
        """What the check finds missing in a repository with these rulesets, answered as GitHub does."""
        base = "https://api.github.com/repos/a/b/rulesets"
        summary = ("name", "target", "enforcement")
        listed = [{"id": number, **{key: entry[key] for key in summary}} for number, entry in enumerate(rulesets)]
        answers = {f"{base}?per_page=100": listed}
        answers |= {f"{base}/{number}": {"id": number, **entry} for number, entry in enumerate(rulesets)}
        return tag_protection.missing_rules(lambda url: json.dumps(answers[url]).encode(), "a/b")

    def changed(self, **changes: object) -> dict:
        """The committed ruleset with other values."""
        return {**self.ruleset, **changes}

    def test_the_committed_ruleset_protects_both_tag_series(self) -> None:
        """The runbook creates it, and the check accepts it."""
        assert self.ruleset["bypass_actors"] == []
        assert tag_protection.required_rules() == {
            (pattern, rule)
            for pattern in ("refs/tags/v*", "refs/tags/packages/go/v*")
            for rule in ("update", "deletion")
        }
        assert self.missing(self.ruleset) == []
        everything = self.changed(conditions={"ref_name": {"include": ["~ALL"], "exclude": []}})
        assert self.missing(everything) == []

    def test_every_gap_is_named(self) -> None:
        """Other rulesets, inactive ones and ones with an exception protect nothing."""
        names = {"include": ["refs/tags/v*", "refs/tags/packages/go/v*"], "exclude": ["refs/tags/v0*"]}
        for entries in (
            (),
            (self.changed(target="branch"),),
            (self.changed(enforcement="evaluate"),),
            (self.changed(conditions={"ref_name": names}),),
        ):
            with self.subTest(entries=entries):
                assert len(self.missing(*entries)) == 4

        only_updates = self.changed(rules=[{"type": "update"}])
        found = ["deletion of refs/tags/packages/go/v*", "deletion of refs/tags/v*"]
        assert self.missing(only_updates) == found
        assert self.missing(only_updates, self.changed(rules=[{"type": "deletion"}])) == []

    def test_no_answer_is_not_a_pass(self) -> None:
        """Neither is a repository that GitHub does not know."""
        assert len(tag_protection.missing_rules(lambda _: None, "a/b")) == 4
        error = tag_protection.verify_registries.RegistryError("down")
        with (
            mock.patch.object(tag_protection.verify_registries, "fetch", side_effect=error),
            mock.patch.object(sys, "stderr", new_callable=io.StringIO) as errors,
        ):
            assert tag_protection.main(["a/b"]) == 1
        assert "down" in errors.getvalue()


class ChangelogTests(unittest.TestCase):
    """The notes are the section of the version, and a release needs complete ones."""

    def notes(self, section: str, before: str = "", heading: str = "## [1.2.3] - 2026-01-02") -> str:
        """The notes of 1.2.3 in a repository with one migration guide."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "docs/migration").mkdir(parents=True)
            (root / "docs/migration/v1.1-to-v1.2.md").write_text("guide", encoding="utf-8")
            text = f"# Changelog\n{before}\n{heading}\n{section}\n## [1.2.2] - 2026-01-01\n\n- Old.\n"
            (root / "CHANGELOG.md").write_text(text, encoding="utf-8")
            return changelog.release_notes(root, "1.2.3")

    def refusal(self, section: str, **options: str) -> str:
        """The reason why the notes are refused."""
        try:
            notes = self.notes(section, **options)
        except changelog.ChangelogError as error:
            return str(error)
        raise AssertionError(f"the notes were accepted: {notes}")

    def test_the_notes_are_the_whole_section_and_nothing_else(self) -> None:
        """A `##` line in a code block does not end the section."""
        section = "Intro.\n\n### Fixed\n\n- One.\n\n```sh\n## not a heading\n```\n\n- Two."
        assert self.notes(f"\n{section}\n") == section

    def test_a_missing_duplicate_or_undated_section_is_refused(self) -> None:
        """The heading must name the version and the date once."""
        assert "found 2" in self.refusal("- A.", before="\n## [1.2.3] - 2026-01-02\n\n- B.\n")
        for heading in ("## [1.2.3-rc.1] - 2026-01-02", "## [1.2.3] - Unreleased", "## [Unreleased]"):
            assert "found 0" in self.refusal("- A.", heading=heading)

    def test_a_section_without_text_is_refused(self) -> None:
        """Headings and comments are not notes."""
        for section in ("", "\n### Added\n\n### Fixed\n", "\n<!-- write\nthis -->\n"):
            assert "is empty" in self.refusal(section)

    def test_a_breaking_change_needs_a_migration_note(self) -> None:
        """Both ways to mark one count, and an empty heading is not a note."""
        entry, group = "### Changed\n\n- **Breaking (core):** x.\n", "### Breaking\n\n- x.\n"
        for breaking in (entry, group):
            assert "has breaking changes" in self.refusal(breaking)
            assert "has breaking changes" in self.refusal(f"{breaking}\n### Migration\n")
            for note in (
                "### Migration\n\n- Do y.",
                "[Guide](https://goldziher.github.io/spikard/migration/v1.1-to-v1.2/#x)",
                "[Guide](docs/migration/v1.1-to-v1.2.md)",
            ):
                assert note in self.notes(f"{breaking}\n{note}\n")
        assert "missing pages of docs/migration: v9" in self.refusal(f"{group}\n[Guide](docs/migration/v9.md)\n")
        assert self.notes("### Breaking\n\n### Fixed\n\n- x.\n")


class ReleaseManifestTests(unittest.TestCase):
    """The gate passes only for the exact set of files."""

    def setUp(self) -> None:
        """Create every expected file, each in a workflow artifact directory of its own."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.expected = release_manifest.expected_files(MATRIX, VERSION)
        for number, entry in enumerate(self.expected):
            name = entry.pattern.replace("*", "x")
            top = "" if name.startswith(release_manifest.DART_ARTIFACT) else f"release-{number}/"
            text = str(number)
            if name.endswith(release_manifest.SIDECAR):
                text = f"{hashlib.sha256(self.built(name.removesuffix('.sha256')).read_bytes()).hexdigest()}  archive\n"
            self.write(f"{top}{name}", text)

    def write(self, name: str, text: str) -> Path:
        """Write one file below the artifact directory."""
        path = self.root / "artifacts" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def check(self) -> subprocess.CompletedProcess[str]:
        """Run the gate."""
        command = [sys.executable, str(SCRIPTS / "release_manifest.py"), "--version", VERSION]
        for name in ("artifacts", "assets", "subjects"):
            command += [f"--{name}", str(self.root / name)]
        return subprocess.run(command, capture_output=True, text=True, check=False)

    def built(self, suffix: str) -> Path:
        """The one built file with a suffix."""
        (path,) = (self.root / "artifacts").rglob(f"*{suffix}")
        return path

    def test_a_complete_release_passes(self) -> None:
        """The assets get checksums, and the attestation covers everything built here."""
        self.write("release-dart/lib/spikard.dart", "a source file")
        result = self.check()
        assert (result.returncode, result.stderr) == (0, "")
        assert f"expected {len(self.expected)} files, found {len(self.expected)}, 0 errors" in result.stdout
        sums = dict(line.split()[::-1] for line in (self.root / "assets/SHA256SUMS").read_text().splitlines())
        assert set(sums) == {entry.pattern for entry in self.expected if entry.asset}
        for name, checksum in sums.items():
            assert hashlib.sha256((self.root / "assets" / name).read_bytes()).hexdigest() == checksum
        subjects = (self.root / "subjects").read_text(encoding="utf-8")
        assert len(subjects.splitlines()) == len(self.expected)
        assert release_manifest.SWIFT_BUNDLE not in subjects

    def test_the_release_serves_what_the_registry_check_expects(self) -> None:
        """verify_registries.py looks for the same assets."""
        wanted = [template.format(version=VERSION) for template in MATRIX.registries["github-release"].assets]
        for binding in MATRIX.bindings.values():
            wanted += platforms.expand_assets(binding, VERSION)
        assets = [entry.pattern for entry in self.expected if entry.asset]
        assert sorted([*assets, release_manifest.CHECKSUMS]) == sorted(wanted)

    def test_every_registry_has_files(self) -> None:
        """One known name for each kind of package."""
        names = {entry.pattern for entry in self.expected}
        assert names >= {
            "spikard-1.2.3rc4.tar.gz",
            f"spikard-node-linux-arm64-musl-{VERSION}.tgz",
            f"spikard-node-wasm-{VERSION}.tgz",
            "spikard-1.2.3.pre.rc.4-x86_64-linux-musl.gem",
            f"spikard-cli-{VERSION}.crate",
            f"spikard-{VERSION}.tar",
            f"Spikard.runtime.osx-x64.{VERSION}.nupkg",
            "macos-arm64/libspikard_ffi.dylib",
            "windows-x86_64/spikard_ffi.dll",
            f"spikard-zig-v{VERSION}.tar.gz",
        }

    def test_a_missing_file_fails(self) -> None:
        """The missing name is printed, and nothing is written for the publish jobs."""
        self.built(f"spikard-node-win32-x64-msvc-{VERSION}.tgz").unlink()
        result = self.check()
        assert result.returncode == 1
        assert f"spikard-node-win32-x64-msvc-{VERSION}.tgz: was not built" in result.stderr
        assert not (self.root / "assets").exists()

    def test_an_empty_duplicate_or_unexpected_file_fails(self) -> None:
        """Each would be published."""
        self.built(f"spikard-core-{VERSION}.crate").write_text("", encoding="utf-8")
        self.write(f"release-extra/spikard-{VERSION}.tar", "again")
        self.write("release-python-old/spikard-1.2.2.tar.gz", "old")
        errors = self.check().stderr
        assert f"spikard-core-{VERSION}.crate: is empty" in errors
        assert f"spikard-{VERSION}.tar: built 2 times" in errors
        assert "release-python-old/spikard-1.2.2.tar.gz: is not expected" in errors

    def test_a_checksum_file_of_another_archive_fails(self) -> None:
        """cmd/setup of Go and PIE refuse an archive that does not match its checksum file."""
        name = f"spikard-go-ffi-{VERSION}-macos-arm64.tar.gz"
        self.built(name).write_text("built again", encoding="utf-8")
        result = self.check()
        assert result.returncode == 1
        assert result.stderr == f"::error::{name}.sha256: does not hold the checksum of {name}\n"
        assert not (self.root / "assets").exists()

    def test_an_empty_list_fails(self) -> None:
        """Neither no artifacts nor no expectation is a pass."""
        shutil.rmtree(self.root / "artifacts")
        (self.root / "artifacts").mkdir()
        assert self.check().returncode == 1
        assert release_manifest.compare([], self.root / "artifacts")[1] == ["the expected list is empty"]


class ElixirChecksumTests(unittest.TestCase):
    """The Hex package finds and verifies the archives of this run."""

    windows = "x86_64-pc-windows-msvc.dll"

    def setUp(self) -> None:
        """Create the archives with the names the build action gives them: `lib` on every platform."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.output = self.root / "checksums.exs"
        self.names = platforms.expand_assets(MATRIX.bindings["elixir"], VERSION)
        for name in self.names:
            self.archive(f"lib{name.removeprefix('lib')}")

    def archive(self, name: str, library: str = "") -> None:
        """Write an archive that holds one library, by default the one it is named after."""
        library = library or name.removesuffix(".tar.gz")
        with tarfile.open(self.root / name, "w:gz") as archive:
            info = tarfile.TarInfo(library)
            info.size = len(library)
            archive.addfile(info, io.BytesIO(library.encode()))

    def run_script(self, command: str) -> tuple[int, str]:
        """Run one command on the directory. Returns the exit code and the errors."""
        arguments = [command, f"--version={VERSION}", f"--artifacts={self.root}"]
        arguments += [f"--output={self.output}"] if command == "write" else []
        with mock.patch.object(sys, "stderr", new_callable=io.StringIO) as errors:
            return elixir_checksums.main(arguments), errors.getvalue()

    def test_the_names_are_those_rustler_precompiled_requests(self) -> None:
        """No `lib` on Windows, and `.so` on macOS."""
        assert f"spikard_nif-v{VERSION}-nif-2.17-{self.windows}.tar.gz" in self.names
        assert f"libspikard_nif-v{VERSION}-nif-2.17-aarch64-apple-darwin.so.tar.gz" in self.names
        assert not [name for name in self.names if name.startswith("lib") == ("windows" in name)]

    def test_the_windows_archives_lose_the_prefix(self) -> None:
        """Outside and inside, with the same library; a second run changes nothing, and other archives stay."""
        before = {path.name for path in self.root.iterdir()}
        assert self.run_script("repack") == (0, "")
        assert {path.name for path in self.root.iterdir()} == set(self.names)
        assert len(before - set(self.names)) == len(MATRIX.bindings["elixir"].settings["artifact_runtimes"])
        name = f"spikard_nif-v{VERSION}-nif-2.16-{self.windows}"
        with tarfile.open(self.root / f"{name}.tar.gz") as archive:
            assert archive.getnames() == [name]
            content = archive.extractfile(name)
            assert content
            assert content.read() == f"lib{name}".encode()
        assert self.run_script("repack") == (0, "")

    def test_nothing_to_repack_fails(self) -> None:
        """A directory without archives is an error."""
        for path in self.root.iterdir():
            path.unlink()
        assert self.run_script("repack")[0] == 1

    def test_lists_every_archive_and_fails_when_one_is_missing(self) -> None:
        """The keys are the names on the GitHub release; a prefixed Windows archive counts as missing."""
        code, errors = self.run_script("write")
        assert code == 1
        assert f"{self.windows}.tar.gz" in errors
        assert self.run_script("repack")[0] == 0
        assert self.run_script("write") == (0, "")
        text = self.output.read_text(encoding="utf-8")
        assert text.startswith("%{\n")
        assert text.endswith("}\n")
        assert text.count("=>") == len(self.names)
        checksum = hashlib.sha256((self.root / self.names[0]).read_bytes()).hexdigest()
        assert f'  "{self.names[0]}" => "sha256:{checksum}",\n' in text

    def test_an_archive_with_another_library_fails(self) -> None:
        """Renaming the archive alone leaves a library that RustlerPrecompiled does not find."""
        assert self.run_script("repack")[0] == 0
        name = f"spikard_nif-v{VERSION}-nif-2.16-{self.windows}.tar.gz"
        self.archive(name, f"lib{name.removesuffix('.tar.gz')}")
        code, errors = self.run_script("write")
        assert code == 1
        assert f"{name} must hold only" in errors


class SwiftBundleTests(unittest.TestCase):
    """The checksum is committed before the tag, and the release uses that bundle."""

    def setUp(self) -> None:
        """A repository with the real manifest at the test version, and the bundle built from its first commit."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "repository"
        self.bundle = Path(directory.name) / "bundle"
        self.root.mkdir()
        self.bundle.mkdir()
        text = (ROOT / swift_bundle.MANIFEST).read_text(encoding="utf-8")
        found = swift_bundle.BINARY_TARGET.search(text)
        assert found, "the committed Package.swift has another layout"
        self.manifest = text.replace(f"/v{found['version']}/", f"/v{VERSION}/").replace(
            f'"{found["checksum"]}"', f'"{swift_bundle.PLACEHOLDER}"'
        )
        sources = {name if "." in name[1:] else f"{name}/lib.rs": "fn a() {}\n" for name in swift_bundle.SOURCES}
        commit(self.root, {swift_bundle.MANIFEST: self.manifest, **sources})
        (self.bundle / swift_bundle.SWIFT_BUNDLE).write_bytes(b"bundle")
        recorded = self.run_script("record", "--bundle", str(self.bundle))
        assert (recorded.returncode, recorded.stderr) == (0, "")

    def run_script(self, command: str, *arguments: str, version: str = VERSION) -> subprocess.CompletedProcess[str]:
        """Run one command on the repository."""
        script = [sys.executable, str(SCRIPTS / "swift_bundle.py"), command, str(self.root)]
        return subprocess.run([*script, "--version", version, *arguments], capture_output=True, text=True, check=False)

    def pin(self) -> None:
        """Pin the checksum and commit it, as the release pull request does."""
        assert self.run_script("pin", "--checksum", CHECKSUM).returncode == 0
        git(self.root, "commit", "--quiet", "--no-verify", "--all", "--message", "pin")

    def test_a_tag_without_a_checksum_is_refused(self) -> None:
        """A rehearsal may run without one."""
        assert self.run_script("status").returncode == 0
        refused = self.run_script("status", "--require-pin")
        assert refused.returncode == 1
        assert "has no checksum" in refused.stderr

    def test_pinning_changes_only_the_checksum(self) -> None:
        """The pinned bundle then belongs to the release."""
        self.pin()
        text = (self.root / swift_bundle.MANIFEST).read_text(encoding="utf-8")
        assert text == self.manifest.replace(swift_bundle.PLACEHOLDER, CHECKSUM)
        assert self.run_script("status", "--require-pin").returncode == 0
        verified = self.run_script("verify", "--bundle", str(self.bundle))
        assert (verified.returncode, verified.stderr) == (0, "")

    def rehearsal_status(self) -> tuple[int, str, str]:
        """The exit code, `pinned` and the errors of `status` in a rehearsal."""
        output = self.root.parent / "output"
        output.write_text("", encoding="utf-8")
        with mock.patch.dict(os.environ, {"GITHUB_OUTPUT": str(output)}):
            result = self.run_script("status", "--rehearsal")
        lines = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
        return result.returncode, lines.get("pinned", ""), result.stderr

    def test_a_rehearsal_after_the_release_builds_its_own_bundle(self) -> None:
        """The pin still names the released bundle, whatever changed since. Until the tag exists it must be used."""
        remote = self.root.parent / "remote"
        git(self.root, "init", "--quiet", "--bare", str(remote))
        git(self.root, "remote", "add", "origin", str(remote))
        assert self.rehearsal_status() == (0, "false", "")
        self.pin()
        commit(self.root, {"crates/lib.rs": "fn b() {}\n"})
        git(self.root, "push", "--quiet", "origin", f"HEAD:refs/tags/v{VERSION}-rc.1")
        assert self.rehearsal_status() == (0, "true", "")
        assert self.run_script("verify", "--bundle", str(self.bundle)).returncode == 1
        git(self.root, "push", "--quiet", "origin", f"HEAD:refs/tags/v{VERSION}")
        assert self.rehearsal_status() == (0, "false", "")
        assert self.run_script("status", "--require-pin").returncode == 0

    def test_a_rehearsal_that_cannot_read_the_tags_fails(self) -> None:
        """An unreachable remote is not a missing tag."""
        self.pin()
        code, pinned, errors = self.rehearsal_status()
        assert (code, pinned) == (1, "")
        assert "cannot read the tags" in errors

    def test_only_a_tag_push_requires_the_pinned_bundle(self) -> None:
        """The job passes the strict option for a push and the other one for a rehearsal."""
        steps = yaml.safe_load((ROOT / ".github/workflows/publish.yaml").read_text(encoding="utf-8"))["jobs"][
            "swift-artifactbundle"
        ]["steps"]
        step = next(step for step in steps if step.get("id") == "pin")
        assert step["env"]["MODE"] == "${{ github.event_name == 'push' && '--require-pin' || '--rehearsal' }}"
        assert step["run"].endswith('status --version "$VERSION" "$MODE"')

    def test_a_manifest_of_another_version_is_refused(self) -> None:
        """A checksum left from the previous release does not pass."""
        self.pin()
        result = self.run_script("status", version="1.2.4")
        assert result.returncode == 1
        assert f"downloads the bundle of {VERSION}, not of 1.2.4" in result.stderr

    def test_another_bundle_is_refused(self) -> None:
        """The bytes must match the manifest."""
        self.pin()
        (self.bundle / swift_bundle.SWIFT_BUNDLE).write_bytes(b"other")
        assert "but Package.swift pins" in self.run_script("verify", "--bundle", str(self.bundle)).stderr

    def test_a_bundle_of_older_sources_is_refused(self) -> None:
        """A change to the Rust code after the build needs a new bundle; a change to the docs does not."""
        self.pin()
        commit(self.root, {"docs/page.md": "text\n"})
        assert self.run_script("verify", "--bundle", str(self.bundle)).returncode == 0
        commit(self.root, {"crates/lib.rs": "fn b() {}\n"})
        refused = self.run_script("verify", "--bundle", str(self.bundle))
        assert refused.returncode == 1
        assert "changed since the bundle was built: crates;" in refused.stderr

    def test_a_squash_merge_keeps_the_bundle(self) -> None:
        """The tag run clones one commit of main, and the commit that built the bundle is on no branch."""
        source = git(self.root, "rev-parse", "HEAD")
        self.pin()
        git(self.root, "checkout", "--quiet", "--orphan", "squashed")
        git(self.root, "commit", "--quiet", "--no-verify", "--message", "squash")
        clone = self.root.parent / "clone"
        git(self.root, "clone", "--quiet", "--depth=1", "--branch=squashed", self.root.as_uri(), str(clone))
        assert source not in git(clone, "rev-list", "--all"), "the clone still has the source commit"
        self.root = clone
        verified = self.run_script("verify", "--bundle", str(self.bundle))
        assert (verified.returncode, verified.stderr) == (0, "")

    def test_an_incomplete_record_is_refused(self) -> None:
        """A source the record does not name was not compared; a commit without a source cannot be recorded."""
        self.pin()
        record = self.bundle / swift_bundle.RECORD
        objects = json.loads(record.read_text(encoding="utf-8"))
        assert objects.keys() == set(swift_bundle.SOURCES)
        del objects["Cargo.lock"]
        record.write_text(json.dumps(objects), encoding="utf-8")
        refused = self.run_script("verify", "--bundle", str(self.bundle))
        assert "changed since the bundle was built: Cargo.lock;" in refused.stderr
        git(self.root, "rm", "--quiet", "Cargo.lock")
        git(self.root, "commit", "--quiet", "--no-verify", "--message", "remove")
        assert "has no Cargo.lock" in self.run_script("record", "--bundle", str(self.bundle)).stderr

    def test_a_malformed_checksum_is_refused(self) -> None:
        """Nothing is written."""
        assert self.run_script("pin", "--checksum", "abc").returncode == 1
        assert (self.root / swift_bundle.MANIFEST).read_text(encoding="utf-8") == self.manifest

    def test_the_listed_sources_exist(self) -> None:
        """A renamed directory would make the comparison pass on nothing."""
        missing = [name for name in swift_bundle.SOURCES if not (ROOT / name).exists()]
        assert missing == []


class GitHubTests(unittest.TestCase):
    """The commands that write to GitHub, against a `gh` that records its arguments."""

    def run_with(self, answers: dict[str, object], *arguments: str) -> tuple[int, list[tuple[str, ...]], str]:
        """Run a command; `answers` maps a part of an API path to its JSON or bytes. Returns the other calls."""
        calls: list[tuple[str, ...]] = []
        body = ""

        def gh(*command: str) -> bytes:
            for part, answer in answers.items():
                if command[0] == "api" and part in command[-1]:
                    return answer if isinstance(answer, bytes) else json.dumps(answer).encode()
            nonlocal body
            if command[:2] == ("release", "view"):
                return json.dumps({"body": answers.get("body", body)}).encode()
            if "--notes" in command:
                body = command[command.index("--notes") + 1].replace("\n", "\r\n")
            calls.append(command)
            return b""

        values = {"GH_REPO": "a/b", "TAG": "v1.2.3", "PRERELEASE": "false"}
        with (
            mock.patch.dict(os.environ, values),
            mock.patch.object(github, "gh", gh),
            mock.patch.object(changelog, "release_notes", return_value="### Fixed\n\n- A bug."),
            mock.patch.object(sys, "stderr", new_callable=io.StringIO) as errors,
        ):
            code = github.main(list(arguments))
        return code, calls, errors.getvalue()

    def test_a_ref_is_created_once_and_never_moved(self) -> None:
        """A second run with the same commit does nothing; another commit fails."""
        ref = "refs/tags/packages/go/v1.2.3"
        longer = {"ref": f"{ref}-rc.1", "object": {"sha": "def"}}

        def create(*found: dict) -> tuple[int, list[tuple[str, ...]], str]:
            return self.run_with({"matching-refs/tags/packages/go/v1.2.3": [list(found)]}, "ref", ref, "abc")

        assert create(longer)[:2] == (0, [("api", "repos/a/b/git/refs", "-f", f"ref={ref}", "-f", "sha=abc")])
        assert create({"ref": ref, "object": {"sha": "abc"}})[:2] == (0, [])
        code, calls, errors = create({"ref": ref, "object": {"sha": "def"}})
        assert (code, calls) == (1, [])
        assert "never moved" in errors

    def test_the_release_is_public_only_after_the_upload(self) -> None:
        """A new release, a re-run with a draft, and a re-run after success."""
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "file").write_text("x", encoding="utf-8")

            def release(*found: dict) -> list[str]:
                code, calls, errors = self.run_with({"releases?": [list(found)]}, "release", directory)
                assert (code, errors) == (0, "")
                assert all("--draft" in call for call in calls if call[1] == "create")
                return [call[1] for call in calls]

            assert release({"tag_name": "v1.2.2", "draft": False}) == ["create", "upload", "edit"]
            assert release({"tag_name": "v1.2.3", "draft": True}) == ["edit", "upload", "edit"]
            assert release({"tag_name": "v1.2.3", "draft": False}) == []

    def test_the_release_text_is_the_changelog_section(self) -> None:
        """Nothing is added to it, and a draft with another text stays a draft."""
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "file").write_text("x", encoding="utf-8")
            _, calls, _ = self.run_with({"releases?": [[]]}, "release", directory)
            assert calls[0][calls[0].index("--notes") + 1] == "### Fixed\n\n- A bug."
            assert "--generate-notes" not in calls[0]
            code, calls, errors = self.run_with({"releases?": [[]], "body": "Release v1.2.3"}, "release", directory)
            assert code == 1
            assert "is not the section of CHANGELOG.md" in errors
            assert not [call for call in calls if "--draft=false" in call]

    def test_no_release_without_files(self) -> None:
        """An empty directory is an error before the first call."""
        with tempfile.TemporaryDirectory() as directory:
            assert self.run_with({}, "release", directory)[:2] == (1, [])

    def test_the_swift_bundle_is_the_newest_and_its_attestation_is_verified(self) -> None:
        """Only files that publish-prepare.yaml signed are accepted; an expired artifact is reported."""
        archive = io.BytesIO()
        with zipfile.ZipFile(archive, "w") as content:
            content.writestr(swift_bundle.SWIFT_BUNDLE, "bundle")
        artifacts = [{"id": 1, "expired": False}, {"id": 3, "expired": True}, {"id": 2, "expired": False}]
        answers = {"artifacts?name=swift-bundle-x": {"artifacts": artifacts}, "artifacts/2/zip": archive.getvalue()}
        with tempfile.TemporaryDirectory() as directory:
            code, calls, _ = self.run_with(answers, "swift-bundle", "swift-bundle-x", directory)
            assert (Path(directory) / swift_bundle.SWIFT_BUNDLE).read_text(encoding="utf-8") == "bundle"
        assert code == 0
        assert [Path(call[2]).name for call in calls] == [swift_bundle.SWIFT_BUNDLE, swift_bundle.RECORD]
        for verified in calls:
            assert verified[:2] == ("attestation", "verify")
            assert verified[-1] == "a/b/.github/workflows/publish-prepare.yaml"
        code, _, errors = self.run_with({"artifacts?": {"artifacts": artifacts[1:2]}}, "swift-bundle", "x", "unused")
        assert code == 1
        assert "or it expired" in errors

    def gated_run(self, jobs: list[tuple[int, str]], ref: str = "refs/tags/v1.2.3", **changed: str) -> tuple[int, str]:
        """Check a release run in which some fields are changed. Returns the exit code and the errors."""
        run = {"path": github.PUBLISH_WORKFLOW, "event": "push", "head_branch": "v1.2.3", "head_sha": "abc", **changed}
        gates = [{"name": github.GATE_NAME, "run_attempt": number, "conclusion": value} for number, value in jobs]
        other = {"name": "Build", "run_attempt": 1, "conclusion": "success"}
        answers = {"runs/7/jobs?": [{"jobs": [other]}, {"jobs": gates}], "runs/7": run}
        with mock.patch.dict(os.environ, {"VERSION": "1.2.3", "GITHUB_REF": ref, "GITHUB_SHA": "abc"}):
            code, calls, errors = self.run_with(answers, "gated-run", "7")
        assert calls == []
        return code, errors

    def test_only_the_gated_release_run_is_published(self) -> None:
        """A rehearsal, another commit, another workflow and a failed or missing gate are refused."""
        passed = [(1, "success")]
        assert self.gated_run(passed) == (0, "")
        assert self.gated_run([(1, "failure"), (2, "success")]) == (0, "")
        assert self.gated_run(passed, path=f"{github.PUBLISH_WORKFLOW}@v1.2.3") == (0, "")
        for name, value in {
            "event": "workflow_dispatch",
            "head_branch": "main",
            "head_sha": "def",
            "path": ".github/workflows/ci.yaml",
        }.items():
            with self.subTest(field=name):
                code, errors = self.gated_run(passed, **{name: value})
                assert code == 1
                assert f"{name} is {value}" in errors
        assert "must run on the tag v1.2.3" in self.gated_run(passed, ref="refs/heads/main")[1]
        assert "is failure, not success" in self.gated_run([(1, "success"), (2, "failure")])[1]
        assert "is missing, not success" in self.gated_run([])[1]
        assert self.run_with({}, "gated-run", "7/../8")[0] == 1

    def test_the_pubdev_workflow_checks_the_run_before_it_reads_it(self) -> None:
        """The check names the real gate job and comes before the download."""
        jobs = yaml.safe_load(PUBLISH.read_text(encoding="utf-8"))["jobs"]
        assert jobs[check_release_flow.GATE]["name"] == github.GATE_NAME
        workflow = yaml.safe_load((WORKFLOWS / "publish-pubdev.yaml").read_text(encoding="utf-8"))
        steps = [f"{step.get('uses', '')} {step.get('run', '')}" for step in workflow["jobs"]["publish-pub"]["steps"]]
        check = next(number for number, step in enumerate(steps) if "github.py gated-run" in step)
        assert check < next(number for number, step in enumerate(steps) if "download-artifact" in step)

    def test_a_failed_request_stops_the_command(self) -> None:
        """A failure is not read as an empty answer."""
        failed = subprocess.CompletedProcess([], 1, b"")
        with (
            mock.patch.object(github.subprocess, "run", return_value=failed),
            mock.patch.dict(os.environ, {"GH_REPO": "a/b"}),
        ):
            assert github.main(["ref", "refs/tags/x", "abc"]) == 1


if __name__ == "__main__":
    unittest.main()
