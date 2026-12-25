"""Tests for the workflow policy check, the ci-ok aggregate, cargo-deny and the advisory issues."""

from __future__ import annotations

import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest import mock

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts/ci/python"
sys.path.insert(0, str(SCRIPTS))

sys.path.insert(0, str(ROOT / "scripts"))

import cargo_deny  # noqa: E402
import check_public_api  # noqa: E402
import check_workflows  # noqa: E402
import ci_ok  # noqa: E402
import file_advisory_issues  # noqa: E402

SHA = "3d3c42e5aac5ba805825da76410c181273ba90b1"
CODEQL_LANGUAGES = {
    "c-ffi": "c-cpp",
    "cli": "rust",
    "csharp": "csharp",
    "go": "go",
    "java": "java-kotlin",
    "kotlin": "java-kotlin",
    "node": "javascript-typescript",
    "python": "python",
    "ruby": "ruby",
    "swift": "swift",
}
PINNED = f"actions/checkout@{SHA} # v7.0.1"


def workflow(uses: str = PINNED, *, trigger: str = "  pull_request:\n", needs: str = "[changes, build]") -> str:
    return (
        f"name: Sample\non:\n{trigger}jobs:\n"
        "  changes:\n    runs-on: ubuntu-latest\n    timeout-minutes: 5\n    steps:\n      - run: 'true'\n"
        f"  build:\n    runs-on: ubuntu-latest\n    timeout-minutes: 5\n    steps:\n      - uses: {uses}\n"
        f"  ci-ok:\n    if: always()\n    needs: {needs}\n    runs-on: ubuntu-latest\n    timeout-minutes: 5\n"
        "    steps:\n      - run: 'true'\n"
    )


def required_workflows() -> dict[str, str]:
    """Every workflow that must have an aggregate, each valid."""
    return {Path(path).name: workflow() for path in check_workflows.REQUIRED_AGGREGATES}


def run_check(text: str | None) -> subprocess.CompletedProcess[str]:
    """Check a tree with the required workflows and the sample, or an empty tree without a sample."""
    return run_check_files({} if text is None else {**required_workflows(), "sample.yaml": text})


def run_check_files(files: dict[str, str]) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory() as directory:
        workflows = Path(directory) / ".github/workflows"
        workflows.mkdir(parents=True)
        for name, text in files.items():
            (workflows / name).write_text(text, encoding="utf-8")
        command = [sys.executable, str(SCRIPTS / "check_workflows.py"), directory]
        return subprocess.run(command, capture_output=True, text=True, check=False)


class CheckWorkflowsTests(unittest.TestCase):
    """Run the policy check on sample workflows."""

    def test_accepts_a_sha_pin_with_a_version_comment(self) -> None:
        """A full SHA with its version passes, and the counts are printed."""
        result = run_check(workflow())
        assert (result.returncode, result.stderr) == (0, "")
        assert (
            "examined 4 uses: lines, 8 run: scripts, 12 jobs and 4 ci-ok jobs in 4 files, found 0 errors"
            in result.stdout
        )

    def test_rejects_references_that_can_move(self) -> None:
        """Tags, branches, short SHAs and image tags fail with their line number."""
        references = ("actions/checkout@v7", "actions/checkout@main", f"actions/checkout@{SHA[:12]}", "docker://a:1")
        for reference in references:
            with self.subTest(reference=reference):
                result = run_check(workflow(reference))
                assert result.returncode == 1
                assert f"sample.yaml:14: {reference} is not pinned" in result.stderr

    def test_rejects_an_input_pasted_into_a_run_script(self) -> None:
        """A run script with an inputs expression fails; the same value passed through env passes."""
        for expression in ("${{ inputs.version }}", "${{ github.event.inputs.tag || 'none' }}"):
            with self.subTest(expression=expression):
                result = run_check(workflow().replace("run: 'true'", f'run: echo "{expression}"', 1))
                assert result.returncode == 1
                assert f"sample.yaml:9: {expression} is pasted into a run script" in result.stderr
        through_env = workflow().replace("run: 'true'", "run: 'true'\n        env:\n          V: ${{ inputs.v }}", 1)
        assert run_check(through_env).returncode == 0

    def test_rejects_a_sha_without_a_version_comment(self) -> None:
        """Dependabot needs the version comment."""
        result = run_check(workflow(f"actions/checkout@{SHA}"))
        assert result.returncode == 1
        assert "no trailing version comment" in result.stderr

    def test_accepts_local_actions(self) -> None:
        """A local action moves with the repository."""
        assert run_check(workflow("./.github/actions/build")).returncode == 0

    def test_finds_a_quoted_and_a_flow_style_reference(self) -> None:
        """YAML style does not hide a reference."""
        count, errors = check_workflows.check_pins(
            "sample.yaml", "steps:\n  - 'uses': \"a/b@v1\"\n  - {name: x, uses: c/d@v2}\n"
        )
        assert (count, len(errors)) == (2, 2)

    def test_fails_when_nothing_was_examined(self) -> None:
        """An empty directory fails."""
        result = run_check(None)
        assert result.returncode == 1
        assert "examined 0 uses: lines" in result.stdout

    def test_rejects_a_job_without_a_timeout(self) -> None:
        """A job on a runner needs a limit."""
        result = run_check(workflow().replace("    timeout-minutes: 5\n", "", 1))
        assert result.returncode == 1
        assert "job changes has no timeout-minutes" in result.stderr

    def test_rejects_a_limit_above_an_hour(self) -> None:
        """A plain limit, one in an expression and one of a matrix leg are all read."""
        limits = (
            "    timeout-minutes: 61\n",
            "    timeout-minutes: ${{ matrix.suite == 'lint' && 45 || 240 }}\n",
            (
                "    timeout-minutes: ${{ matrix.timeout-minutes || 45 }}\n"
                "    strategy:\n      matrix:\n        include:\n          - timeout-minutes: 90\n"
            ),
        )
        for limit, minutes in zip(limits, (61, 240, 90), strict=True):
            with self.subTest(minutes=minutes):
                result = run_check(workflow().replace("    timeout-minutes: 5\n", limit, 1))
                assert result.returncode == 1
                assert f"job changes may run for {minutes} minutes" in result.stderr

    def test_rejects_an_aggregate_that_misses_a_job(self) -> None:
        """Every job is in needs."""
        result = run_check(workflow(needs="[changes]"))
        assert result.returncode == 1
        assert "ci-ok does not need build" in result.stderr

    def test_rejects_a_path_filter_that_hides_the_aggregate(self) -> None:
        """The aggregate reports on every pull request."""
        result = run_check(workflow(trigger="  pull_request:\n    paths: [src/**]\n"))
        assert result.returncode == 1
        assert "pull_request has a paths filter" in result.stderr

    def test_names_the_four_required_workflows(self) -> None:
        """The list matches the checks the ruleset requires."""
        expected = ["ci-bindings.yaml", "ci-rust.yaml", "ci-validate.yaml"]
        assert sorted(required_workflows()) == expected

    def test_rejects_a_required_workflow_without_an_aggregate(self) -> None:
        """Removing the ci-ok job from one workflow fails and names it."""
        for name, text in required_workflows().items():
            with self.subTest(name=name):
                result = run_check_files({**required_workflows(), name: without_aggregate(text)})
                assert result.returncode == 1
                assert result.stderr == f"::error::.github/workflows/{name}: has no ci-ok job\n"

    def test_rejects_a_missing_required_workflow(self) -> None:
        """Removing or renaming a required workflow fails and names it."""
        files = required_workflows()
        del files["ci-rust.yaml"]
        result = run_check_files(files)
        assert result.returncode == 1
        assert result.stderr == "::error::.github/workflows/ci-rust.yaml: required workflow not found\n"

    def test_rejects_a_tree_without_any_aggregate(self) -> None:
        """Zero aggregates is one error per required workflow."""
        result = run_check_files({name: without_aggregate(text) for name, text in required_workflows().items()})
        assert result.returncode == 1
        assert "and 0 ci-ok jobs in 3 files, found 3 errors" in result.stdout


def without_aggregate(text: str) -> str:
    """The sample workflow with its last job, ci-ok, removed."""
    return text[: text.index("  ci-ok:\n")]


def needs(result: str, changed: str | None = "true", changes: str = "success") -> dict[str, dict]:
    outputs = {} if changed is None else {"build": changed}
    return {"changes": {"result": changes, "outputs": outputs}, "build": {"result": result, "outputs": {}}}


class CiOkTests(unittest.TestCase):
    """Give the aggregate each result a needed job can have."""

    def test_passes_a_success_and_a_filtered_skip(self) -> None:
        """Success and an explained skip pass."""
        assert ci_ok.blocking(needs("success")) == []
        assert ci_ok.blocking(needs("skipped", "false")) == []

    def test_blocks_failures_and_cancellations(self) -> None:
        """Failed and cancelled jobs block."""
        for result in ("failure", "cancelled"):
            with self.subTest(result=result):
                assert ci_ok.blocking(needs(result)) == [f"build: {result}"]

    def test_blocks_a_skip_the_filter_does_not_explain(self) -> None:
        """A skip needs a "false" from the filter."""
        for changed in ("true", "", None):
            with self.subTest(changed=changed):
                assert len(ci_ok.blocking(needs("skipped", changed))) == 1

    def test_blocks_when_the_filter_job_did_not_succeed(self) -> None:
        """Without a filter result, nothing is explained."""
        assert "changes: failure" in ci_ok.blocking(needs("skipped", None, changes="failure"))

    def test_blocks_when_there_is_nothing_to_check(self) -> None:
        """Empty needs block."""
        assert len(ci_ok.blocking({})) == 1
        assert len(ci_ok.blocking({"changes": {"result": "success", "outputs": {}}})) == 1


DENY_LOG = """\
error[vulnerability]: sample
   |- ID: RUSTSEC-2026-0001
   |- Advisory: https://rustsec.org/advisories/RUSTSEC-2026-0001
error[unsound]: sample
   |- ID: RUSTSEC-2026-0002
error[unsound]: sample
   |- ID: RUSTSEC-2026-0002
warning[advisory-not-detected]: advisory was not encountered
   |  { id = "RUSTSEC-2026-0003", reason = "sample" },
"""


def file_issues(log: str | None, open_titles: list[str]) -> list[str]:
    """Run the script against a fake gh and return the titles of the issues it creates."""
    created = []

    def gh(*arguments: str) -> str:
        if arguments[:2] == ("issue", "list"):
            return json.dumps([{"number": number, "title": title} for number, title in enumerate(open_titles, 1)])
        assert arguments[:2] == ("issue", "create")
        created.append(arguments[arguments.index("--title") + 1])
        return "https://example.invalid/issue"

    environment = {"GITHUB_REPOSITORY": "owner/repository", "RUN_URL": "https://example.invalid/run"}
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "deny.log"
        if log is not None:
            path.write_text(log, encoding="utf-8")
        with (
            mock.patch.dict(os.environ, environment),
            mock.patch.object(file_advisory_issues, "gh", gh),
            redirect_stdout(io.StringIO()),
        ):
            assert file_advisory_issues.main(["file_advisory_issues.py", str(path)]) == 0
    return created


class FileAdvisoryIssuesTests(unittest.TestCase):
    """Give the script a log and the issues that are already open."""

    def test_opens_one_issue_for_each_reported_advisory(self) -> None:
        """A repeated advisory counts once, and an unused ignore entry does not count."""
        assert file_issues(DENY_LOG, []) == [
            "fix(core): resolve RUSTSEC-2026-0001",
            "fix(core): resolve RUSTSEC-2026-0002",
        ]

    def test_files_a_new_advisory_while_another_issue_is_open(self) -> None:
        """An open issue covers only the advisory it names."""
        open_titles = ["fix(core): resolve RUSTSEC-2026-0001"]
        assert file_issues(DENY_LOG, open_titles) == ["fix(core): resolve RUSTSEC-2026-0002"]

    def test_files_nothing_without_a_reported_advisory(self) -> None:
        """A failed ban check and a missing log name no advisory."""
        assert file_issues("error[banned]: sample\n", []) == []
        assert file_issues(None, []) == []


# poly.toml excludes the generated plugin packages, and ai-rulez-validation.yml checks them. ~keep
NOT_LINTED = ("plugin/", "skills/", ".agents/", ".claude-plugin/")


def tracked_files() -> list[str]:
    """Every file git tracks, relative to the root."""
    git = shutil.which("git")
    assert git is not None
    return subprocess.run(
        [git, "ls-files"], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True
    ).stdout.splitlines()


def run_commands(commands: str, tasks: dict[str, dict]) -> str:
    """The commands, followed by those of every task they start, directly or through another task."""
    started: set[str] = set()
    while True:
        # ~keep A list entry `{ task = "name" }` is a dictionary, and str() shows it as {'task': 'name'}.
        new = {
            name
            for name in tasks.keys() - started
            if re.search(rf"(?:mise run |'task': '){re.escape(name)}(?![\w:-])", commands)
        }
        if not new:
            return commands
        started |= new
        for name in sorted(new):
            depends = tasks[name].get("depends", [])
            entries = [{"task": other} for other in ([depends] if isinstance(depends, str) else depends)]
            commands += f"\n{entries}{tasks[name].get('run', '')}"


class RepositoryWorkflowTests(unittest.TestCase):
    """Check what one workflow of this repository relies on in another."""

    def read(self, name: str) -> dict:
        """The parsed workflow."""
        return yaml.safe_load((ROOT / ".github/workflows" / name).read_text(encoding="utf-8"))

    def filters(self, name: str, job: str) -> set[str]:
        """The paths that start a job."""
        steps = self.read(name)["jobs"]["changes"]["steps"]
        filters = next(step["with"]["filters"] for step in steps if step.get("id") == "filter")
        return set(yaml.safe_load(filters)[job])

    def test_a_change_that_can_make_the_e2e_suites_stale_starts_the_freshness_check(self) -> None:
        """The binding legs run the committed suites, so only `alef verify` can see that they are stale."""
        bindings = self.read("ci-bindings.yaml")["jobs"]["bindings"]["steps"]
        assert "mise run ${{ matrix.language }}:e2e" in [step.get("run") for step in bindings]
        validate = self.read("ci-validate.yaml")["jobs"]["validate"]["steps"]
        assert "mise run alef:verify" in [step.get("run") for step in validate]
        inputs = {"alef.toml", "spikard-http.toml", "crates/**", "fixtures/**", "e2e/**", "packages/**"}
        validated = self.filters("ci-validate.yaml", "validate")
        assert "*" in validated, "every file at the root"
        assert {path for path in inputs if "/" in path} <= validated
        assert inputs <= self.filters("ci-bindings.yaml", "bindings")

    def test_every_linted_file_starts_the_lint(self) -> None:
        """`poly lint .` reads the whole repository, so a file outside the filter fails for the next pull request."""
        filters = self.filters("ci-validate.yaml", "validate")
        assert "*" in filters
        folders = tuple(entry.removesuffix("**") for entry in filters if entry.endswith("/**"))
        assert len(folders) + 1 == len(filters), "only whole directories, and the files at the root"
        files = tracked_files()
        assert files
        missed = [path for path in files if "/" in path and not path.startswith((*folders, *NOT_LINTED))]
        assert missed == []

    def test_a_file_that_the_rust_tests_read_starts_the_rust_job(self) -> None:
        """A path literal that leaves crates/ names an input of the tests, which `crates/**` does not cover."""
        literal = re.compile(r'"(?:\.\./){2,}((?:docs|examples|fixtures|testing_data)/?[^"]*|alef\.toml|config\.m4)"')
        sources = [path for folder in ("src", "tests") for path in ROOT.glob(f"crates/*/{folder}/**/*.rs")]
        inputs = {name for path in sources for name in literal.findall(path.read_text(encoding="utf-8"))}
        assert {"alef.toml", "docs/mcp.md", "examples/sql/get-user"} <= inputs
        filters = self.filters("ci-rust.yaml", "rust")
        folders = tuple(entry.removesuffix("**") for entry in filters if entry.endswith("/**"))
        assert [name for name in sorted(inputs) if name not in filters and not f"{name}/".startswith(folders)] == []

    def test_a_failed_api_check_offers_the_snapshots_and_still_fails(self) -> None:
        """Taking them needs a build with the pinned toolchain, which not every contributor has."""
        steps = self.read("ci-rust.yaml")["jobs"]["api"]["steps"]
        check = next(index for index, step in enumerate(steps) if step.get("id") == "api")
        assert "mise run rust:api:check" in steps[check]["run"]
        assert not any("continue-on-error" in step for step in steps)
        take, upload = steps[check + 1 :]
        assert take["run"] == "mise run rust:api:snapshot"
        written = [f"{check_public_api.spec_dir(Path(), crate)}/" for crate in check_public_api.CRATES]
        assert upload["with"]["path"].split() == written
        assert {step["if"] for step in (take, upload)} == {"${{ failure() && steps.api.outcome == 'failure' }}"}

    def test_a_failed_rust_test_offers_the_codegen_snapshots_and_still_fails(self) -> None:
        """The task writes every snapshot that a test compares, and the artifact holds what it writes."""
        steps = self.read("ci-rust.yaml")["jobs"]["test"]["steps"]
        coverage = next(index for index, step in enumerate(steps) if step.get("id") == "coverage")
        assert not any("continue-on-error" in step for step in steps)
        write, upload = steps[coverage + 1 : coverage + 3]
        assert write["run"] == "mise run codegen:snapshots"
        assert {step["if"] for step in (write, upload)} == {"${{ failure() && steps.coverage.outcome == 'failure' }}"}

        task = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]["codegen:snapshots"]
        sources = {
            path: path.read_text(encoding="utf-8")
            for crate in ("cli", "codegen")
            for path in ROOT.glob(f"crates/spikard-{crate}/tests/*.rs")
        }
        comparing = {path: text for path, text in sources.items() if "SPIKARD_UPDATE_" in text}
        assert set(re.findall(r"--test (\w+)", task["run"])) == {path.stem for path in comparing}
        variables = {name for text in comparing.values() for name in re.findall(r"SPIKARD_UPDATE_[A-Z]+", text)}
        assert set(task["env"]) == variables

        uploaded = tuple(upload["with"]["path"].split())
        literal = re.compile(r'"((?:\.\./\.\./docs/|tests/(?:fixtures|snapshots)/)[^"]*)"')
        written = {
            (path.parents[1] / name).resolve().relative_to(ROOT).as_posix()
            for path, text in comparing.items()
            for name in literal.findall(text)
        }
        assert len(written) > len(uploaded)
        assert [name for name in sorted(written) if not f"{name}/".startswith(uploaded)] == []

    def test_every_e2e_task_has_one_leg(self) -> None:
        """A language with a generated suite is tested, and only once."""
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        languages = sorted(name.removesuffix(":e2e") for name in tasks if name.endswith(":e2e"))
        jobs = self.read("ci-bindings.yaml")["jobs"]
        legs = [leg for name in ("bindings", "ffi-bindings") for leg in jobs[name]["strategy"]["matrix"]["include"]]
        assert languages
        assert sorted(leg["language"] for leg in legs) == languages

    def test_one_job_builds_the_c_library_for_every_linux_leg(self) -> None:
        """Neither a step nor `alef test` may build it again, and a leg without a build must download it."""
        jobs = self.read("ci-bindings.yaml")["jobs"]
        builds = "cargo build --locked --release -p spikard-ffi"
        assert builds in [step.get("run") for step in jobs["ffi"]["steps"]]
        (upload,) = [step["with"] for step in jobs["ffi"]["steps"] if "upload-artifact@" in step.get("uses", "")]
        shared = jobs["ffi-bindings"]
        assert "ffi" in shared["needs"]
        assert set(shared["env"]) == {"SPIKARD_FFI_PREBUILT"}
        (download,) = [step for step in shared["steps"] if "download-artifact@" in step.get("uses", "")]
        assert download["if"] == "env.SPIKARD_FFI_PREBUILT"
        assert download["with"]["name"] == upload["name"]
        assert {str(Path(path).parent) for path in upload["path"].split()} == {download["with"]["path"]}
        (own,) = [step["if"] for step in shared["steps"] if step.get("run") == builds]
        assert own == "matrix.language == 'swift'"
        tests = tomllib.loads((ROOT / "alef.toml").read_text(encoding="utf-8"))["crates"][0]["test"]
        uses_it = {name for name, test in tests.items() if "-p spikard-ffi" in str(test.get("before"))}
        legs = {leg["language"] for leg in shared["strategy"]["matrix"]["include"]}
        assert legs == uses_it - {"swift", "kotlin_android"}
        guard = '{ test -n "${SPIKARD_FFI_PREBUILT:-}" || cargo build --release -p spikard-ffi; } && '
        assert [name for name in sorted(legs) if not tests[name]["before"].startswith(guard)] == []

    def test_a_prebuilt_library_skips_only_its_own_build(self) -> None:
        """The other commands of the hook still run, and a failed build still stops it."""
        tests = tomllib.loads((ROOT / "alef.toml").read_text(encoding="utf-8"))["crates"][0]["test"]
        shell = shutil.which("sh")
        assert shell is not None
        with tempfile.TemporaryDirectory() as directory:
            cargo = Path(directory) / "cargo"
            cargo.write_text('#!/bin/sh\necho "$*"\ncase "$*" in *"$FAIL"*) exit 1 ;; esac\n', encoding="utf-8")
            cargo.chmod(0o755)
            ffi, mock_server = "build --release -p spikard-ffi", "build --manifest-path e2e/rust/Cargo.toml"
            for prebuilt, fail, expected in (("", "none", [ffi, mock_server]), ("1", "none", [mock_server])):
                variables = {"PATH": directory, "SPIKARD_FFI_PREBUILT": prebuilt, "FAIL": fail}
                command = [shell, "-c", tests["csharp"]["before"]]
                result = subprocess.run(command, env=variables, check=False, capture_output=True, text=True)
                calls = result.stdout.splitlines()
                assert (result.returncode, len(calls)) == (0, len(expected))
                assert all(call.startswith(start) for call, start in zip(calls, expected, strict=True))
            variables = {"PATH": directory, "SPIKARD_FFI_PREBUILT": "", "FAIL": "spikard-ffi"}
            result = subprocess.run(command, env=variables, check=False, capture_output=True, text=True)
            assert (result.returncode, result.stdout.split("\n")) == (1, [ffi, ""])

    def test_a_job_runs_every_test_script(self) -> None:
        """A test file that no job names passes for ever."""
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        workflows = "".join(path.read_text(encoding="utf-8") for path in check_workflows.workflow_files(ROOT))
        commands = run_commands(re.sub(r"^\s*#.*$", "", workflows, flags=re.MULTILINE), tasks)
        name = re.compile(r"(?:test_.+\.py|.+\.test\.mjs|.+\.bats)$")
        folders = ("scripts/", "crates/", "tools/", "mise-tasks/", "examples/tests/")
        scripts = [Path(path) for path in tracked_files() if path.startswith(folders) and name.match(Path(path).name)]
        assert Path("scripts/tests/test_ci_scripts.py") in scripts
        # ~keep package_tests.py runs all of crates/spikard-node with vitest and fails when a leg runs no test.
        legs = self.read("ci-bindings.yaml")["jobs"]["bindings"]["strategy"]["matrix"]["include"]
        if any(leg["language"] == "node" and leg.get("package-tests") for leg in legs):
            scripts = [path for path in scripts if Path("crates/spikard-node/tests") not in path.parents]
        # ~keep pytest takes a directory, unittest and node a file.
        run = [path for path in scripts if f"{path}" in commands or f"pytest {path.parent}" in commands]
        assert [str(path) for path in scripts if path not in run] == []

    def test_the_commands_of_a_job_include_those_of_nested_tasks(self) -> None:
        """A task starts another one by an entry, by its shell or as a dependency. A longer name is another task."""
        tasks = {
            "a": {"run": ["one", {"task": "b"}]},
            "b": {"run": "two && mise run c:d", "depends": ["e"]},
            "c:d": {"run": "three"},
            "c": {"run": "not started"},
            "e": {"depends": "a", "run": "four"},
        }
        commands = run_commands("mise run a", tasks)
        assert [word for word in ("one", "two", "three", "four", "not started") if word in commands] == [
            "one",
            "two",
            "three",
            "four",
        ]

    def test_no_task_hides_a_failure(self) -> None:
        """`|| true` makes a check pass whatever it found. Only a removal may find nothing to do."""
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        hidden = {name for name, task in tasks.items() if re.search(r"\|\|\s*(?:true|:)", str(task.get("run", "")))}
        assert hidden == {"clean", "pre-commit:uninstall"}
        files = sorted(path for path in (ROOT / "mise-tasks").rglob("*.sh"))
        assert files
        # ~keep In an assignment, `|| true` turns "grep found nothing" into an empty value, which the script then reads.
        hiding = re.compile(r"^(?!.*\$\().*\|\|\s*(?:true|:)", re.MULTILINE)
        assert [path.name for path in files if hiding.search(path.read_text(encoding="utf-8"))] == []

    def test_the_scaffold_check_runs_and_blocks_nothing(self) -> None:
        """No registry has the version of the checkout before its release, so only this job may ignore a failure."""
        jobs = self.read("ci-rust.yaml")["jobs"]
        assert [name for name, job in jobs.items() if job.get("continue-on-error")] == ["scaffold"]
        assert [step["run"] for step in jobs["scaffold"]["steps"] if "run" in step] == [
            "mise run scaffold:registry:check"
        ]
        task = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]["scaffold:registry:check"]
        script = task["run"][-1].split()[1]
        assert (ROOT / script).is_file()

    def test_a_pull_request_runs_the_prose_check_of_the_docs_site(self) -> None:
        """docs.yaml runs after the merge, when a finding already stops the site from being deployed."""
        workflow = self.read("ci-validate.yaml")
        assert "pull_request" in workflow[True]
        job = workflow["jobs"]["prose"]
        assert "if" not in job
        assert "scripts/ci/docs/textlint.sh" in [step.get("run") for step in job["steps"]]
        assert "prose" in workflow["jobs"]["ci-ok"]["needs"]

    def test_codeql_analyzes_every_published_language_and_the_workflows(self) -> None:
        """No language is analyzed twice: the second upload would replace the first."""
        bindings = set(tomllib.loads((ROOT / "platforms.toml").read_text(encoding="utf-8"))["bindings"])
        # ~keep Swift, Kotlin and Rust have no entry in platforms.toml. CodeQL supports neither PHP, Elixir, Dart nor Zig.
        published = (bindings | {"swift", "kotlin", "cli"}) - {"php", "elixir", "dart", "zig"}
        jobs = self.read("codeql.yml")["jobs"]
        legs = [leg for job in jobs.values() for leg in job["strategy"]["matrix"]["include"]]
        analyzed = [language for leg in legs for language in leg["languages"].split(",")]
        assert sorted(analyzed) == sorted({CODEQL_LANGUAGES[name] for name in published} | {"actions"})
        assert len({leg["name"] for leg in legs}) == len(legs)

    def test_every_rust_pin_is_the_toolchain_file_or_the_msrv(self) -> None:
        """A pin left behind installs components and targets for a toolchain that cargo then does not use."""
        channel = tomllib.loads((ROOT / "rust-toolchain.toml").read_text(encoding="utf-8"))["toolchain"]["channel"]
        manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        msrv = manifest["workspace"]["package"]["rust-version"]
        files = check_workflows.workflow_files(ROOT)
        pins = {
            (path.name, pin)
            for path in files
            for pin in re.findall(r'(?:toolchain|TOOLCHAIN): "([\d.]+)"', path.read_text(encoding="utf-8"))
        }
        assert {"ci-rust.yaml", "publish.yaml", "action.yml"} <= {name for name, _ in pins}
        assert {pin for _, pin in pins} == {channel}
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        assert f"cargo +{msrv} check" in tasks["rust:check:msrv"]["run"]
        lint = (ROOT / ".github/workflows/ci-rust.yaml").read_text(encoding="utf-8")
        assert re.findall(r"rustup toolchain install (\S+)", lint) == [msrv]
        published = self.read("test-published-packages.yaml")["jobs"]["test-rust"]["strategy"]["matrix"]
        assert published["rust-version"] == ["stable", msrv]


class CargoDenyTests(unittest.TestCase):
    """Check which manifests cargo-deny reads, with cargo itself replaced."""

    def test_every_shipped_lockfile_is_checked(self) -> None:
        """Each committed Cargo.lock outside the example and test projects belongs to a checked manifest."""
        git = shutil.which("git")
        assert git is not None
        command = [git, "ls-files", "*Cargo.lock"]
        listing = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.split()
        shipped = {path for path in listing if not path.startswith(("e2e/", "examples/", "test_apps/"))}
        checked = {path.removesuffix("toml") + "lock" for path in cargo_deny.manifests(ROOT)}
        assert len(shipped) > 1
        assert checked == shipped

    def test_only_a_listed_manifest_skips_bans(self) -> None:
        """Advisories, licenses and sources run for every manifest."""
        for manifest in cargo_deny.manifests(ROOT):
            checks = cargo_deny.command(ROOT, manifest)
            checks = checks[checks.index("check") + 1 :]
            expected = [c for c in cargo_deny.CHECKS if c != "bans" or manifest not in cargo_deny.WITHOUT_BANS]
            assert checks == expected
            assert "advisories" in checks

    def test_a_failure_does_not_hide_later_manifests(self) -> None:
        """The run fails when the first manifest fails, after it checked all of them."""
        results = [mock.Mock(returncode=code) for code in (1, 0, 0, 0, 0)]
        with (
            mock.patch.object(cargo_deny.shutil, "which", return_value="cargo"),
            mock.patch.object(cargo_deny.subprocess, "run", side_effect=results) as run,
            redirect_stdout(io.StringIO()) as output,
        ):
            assert cargo_deny.main() == 1
        assert run.call_count == len(cargo_deny.manifests(ROOT)) == len(results)
        assert "checked 5 manifests, 1 failed" in output.getvalue()

    def test_an_empty_exclude_list_is_an_error(self) -> None:
        """A moved crate list must not reduce the check to the workspace without notice."""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text('[workspace]\nexclude = ["e2e/*"]\n', encoding="utf-8")
            try:
                found = cargo_deny.manifests(root)
            except ValueError as error:
                found = str(error)
        assert found == "workspace.exclude in Cargo.toml names no crate"


if __name__ == "__main__":
    unittest.main()
