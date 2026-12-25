"""Tests for the workflow policy check and the ci-ok aggregate."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
SCRIPTS = ROOT / "scripts/ci/python"
sys.path.insert(0, str(SCRIPTS))

import check_workflows  # noqa: E402
import ci_ok  # noqa: E402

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


def run_check(text: str | None) -> subprocess.CompletedProcess[str]:
    with tempfile.TemporaryDirectory() as directory:
        workflows = Path(directory) / ".github/workflows"
        workflows.mkdir(parents=True)
        if text is not None:
            (workflows / "sample.yaml").write_text(text, encoding="utf-8")
        command = [sys.executable, str(SCRIPTS / "check_workflows.py"), directory]
        return subprocess.run(command, capture_output=True, text=True, check=False)


class CheckWorkflowsTests(unittest.TestCase):
    """Run the policy check on sample workflows."""

    def test_accepts_a_sha_pin_with_a_version_comment(self) -> None:
        """A full SHA with its version passes, and the counts are printed."""
        result = run_check(workflow())
        assert (result.returncode, result.stderr) == (0, "")
        assert (
            "examined 1 uses: lines, 2 run: scripts, 3 jobs and 1 ci-ok jobs in 1 files, found 0 errors"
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
        assert inputs <= self.filters("ci-validate.yaml", "validate")
        assert inputs <= self.filters("ci-bindings.yaml", "bindings")

    def test_every_e2e_task_has_one_leg(self) -> None:
        """A language with a generated suite is tested, and only once."""
        tasks = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))["tasks"]
        languages = sorted(name.removesuffix(":e2e") for name in tasks if name.endswith(":e2e"))
        legs = self.read("ci-bindings.yaml")["jobs"]["bindings"]["strategy"]["matrix"]["include"]
        assert languages
        assert sorted(leg["language"] for leg in legs) == languages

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


if __name__ == "__main__":
    unittest.main()
