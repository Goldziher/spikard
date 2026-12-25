"""Check that the publish workflows build everything first, publish once, and hold only the permissions they need.

usage: check_release_flow.py [repository-root]

For every publish*.yaml:
1. The workflow level grants nothing (`permissions: {}`), and every job declares its own `permissions`.
2. No script moves a tag or forces a push.
3. A job that uses a secret, publishes with an identity token, or can write to the repository or start another workflow
   runs in the `release` environment.

For publish.yaml:
4. It starts on a pushed tag and as a rehearsal, never on a published release.
5. Every job that can change something outside the run is skipped in a rehearsal, and whenever any job before the gate
   fails. This is evaluated by failing each of those jobs in turn.
6. A publish job reads only artifacts the gate examined, and every artifact lives long enough for a re-run. No other
   action uploads a `release-*` artifact, because its retention cannot be read here.
7. The GitHub release waits for the verification of every registry before it. The Homebrew jobs run for a stable version
   only, because the tap has one formula.

For plugin-artifacts.yaml, which a maintainer starts by hand:
   Every job that publishes with an identity token runs in the `release` environment, as in rule 3. PyPI and npm match
   the environment of the token against their trusted publisher.

For release-rehearsal.yaml:
8. It cannot publish. No job names a secret or an environment, calls another workflow, or holds a write permission other
   than the two in REHEARSAL_WRITES. It runs on a schedule and by hand, every job of rehearsal.REHEARSALS exists, and
   the report waits for every other job.

For all of them:
9. publish.yaml uploads every artifact that a job downloads. download-artifact accepts a pattern that matches nothing.

Prints what was examined, and exits 1 when a rule is broken or when nothing was examined.
"""

from __future__ import annotations

import re
import sys
from functools import cache
from pathlib import Path

import platforms
import rehearsal
import yaml

PUBLISH = "publish.yaml"
GATE = "gate"
RELEASE_JOB = "github-release"
VERIFY_JOBS = ("verify-registries", "verify-release-dependent")
ENVIRONMENT = "release"
PUSH_ONLY = "${{ github.event_name == 'push' }}"
# A release candidate skips these jobs, and a rehearsal does too. ~keep
STABLE_ONLY = "${{ github.event_name == 'push' && needs.prepare.outputs.prerelease == 'false' }}"
EVENTS = {"push", "workflow_dispatch"}
PLUGINS = "plugin-artifacts.yaml"
REHEARSAL = "release-rehearsal.yaml"
REHEARSAL_EVENTS = {"schedule", "workflow_dispatch"}
# `actions` starts publish.yaml by hand, which never publishes; `issues` reports a failure. ~keep
REHEARSAL_WRITES = {("build", "actions"), ("report", "issues")}
ANY_SECRET = re.compile(r"\bsecrets\b")
RETENTION_DAYS = 30
RELEASE_ARTIFACT = "release-"
EXPRESSION = re.compile(r"\$\{\{.*?\}\}")
DOWNLOADERS = ("actions/download-artifact@", "./.github/actions/staged-packages")
GATED_ARTIFACTS = re.compile(r"release-|github-release$|homebrew-bottle-json-")
STATUS_FUNCTION = re.compile(r"\b(?:always|cancelled|failure)\(\)")
MOVED_REF = re.compile(r"tag -f|push .* -f|--force\b|--force-with-lease|git tag -d|push .*--delete")
SECRET = re.compile(r"secrets\.(?!GITHUB_TOKEN\b)\w+")

Jobs = dict[str, dict]


def needs_of(job: dict) -> list[str]:
    """The jobs a job waits for."""
    needs = job.get("needs", [])
    return [needs] if isinstance(needs, str) else list(needs)


def ancestors(jobs: Jobs, name: str) -> set[str]:
    """Every job that must finish before a job, directly or through others."""
    found: set[str] = set()
    pending = needs_of(jobs[name])
    while pending:
        current = pending.pop()
        if current not in found:
            found.add(current)
            pending += needs_of(jobs[current])
    return found


def jobs_that_run(jobs: Jobs, event: str, failing: str | None = None) -> set[str]:
    """The jobs GitHub starts for an event, when one job fails and every other one succeeds.

    A job without a status function in its `if` starts only when every ancestor succeeded. A job with one is counted as
    started, which is the unsafe assumption.
    """

    def guarded(name: str) -> bool:
        """Whether a job keeps GitHub's default of running only after a success."""
        return not STATUS_FUNCTION.search(str(jobs[name].get("if", "")))

    started = {name for name, job in jobs.items() if event == "push" or job.get("if") not in (PUSH_ONLY, STABLE_ONLY)}
    while blocked := {
        name
        for name in started
        if guarded(name) and any(need == failing or need not in started for need in ancestors(jobs, name))
    }:
        started -= blocked
    return started


def uses_credentials(job: dict) -> bool:
    """Whether a job holds a stored secret, or an identity token for something other than an attestation."""
    permissions = job.get("permissions") or {}
    identity = permissions.get("id-token") == "write" and permissions.get("attestations") != "write"
    return identity or bool(SECRET.search(str(job)))


def changes_something(job: dict) -> bool:
    """Whether a job can publish, or write to the repository."""
    permissions = job.get("permissions") or {}
    return uses_credentials(job) or any(permissions.get(scope) == "write" for scope in ("contents", "actions"))


def check_permissions(path: str, workflow: dict) -> list[str]:
    """Rules 1 and 3."""
    errors = []
    if workflow.get("permissions") != {}:
        errors.append(f"{path}: the workflow level must have `permissions: {{}}`")
    for name, job in workflow["jobs"].items():
        if not isinstance(job.get("permissions"), dict):
            errors.append(f"{path}: job {name} declares no permissions")
        elif changes_something(job) and job.get("environment") != ENVIRONMENT:
            errors.append(f"{path}: job {name} can publish or write outside the {ENVIRONMENT} environment")
    return errors


def check_moved_refs(path: str, text: str) -> list[str]:
    """Rule 2."""
    return [
        f"{path}:{number}: a published ref is never moved: {line.strip()}"
        for number, line in enumerate(text.splitlines(), 1)
        if MOVED_REF.search(line)
    ]


def check_triggers(path: str, workflow: dict) -> list[str]:
    """Rule 4."""
    # YAML 1.1 reads the bare key `on` as the boolean True. ~keep
    triggers = workflow.get("on", workflow.get(True))
    errors = []
    if set(triggers) != EVENTS:
        errors.append(f"{path}: starts on {', '.join(triggers)}; it must start on {', '.join(sorted(EVENTS))}")
    elif set(triggers["push"] or {}) != {"tags"}:
        errors.append(f"{path}: the push trigger must name tags only")
    return errors


def check_order(path: str, jobs: Jobs) -> tuple[int, list[str]]:
    """Rules 5 and 7; the number of simulated failures comes first."""
    if not {GATE, RELEASE_JOB, *VERIFY_JOBS} <= jobs.keys():
        return 0, [f"{path}: needs the jobs {', '.join((GATE, *VERIFY_JOBS, RELEASE_JOB))}"]
    before = ancestors(jobs, GATE)
    publishing = {name for name, job in jobs.items() if changes_something(job)}
    if not before or not publishing:
        return 0, [f"{path}: found no build job or no publish job"]
    errors = [
        f"{path}: job {name} is neither before nor after {GATE}"
        for name in sorted(jobs.keys() - before - {GATE})
        if GATE not in ancestors(jobs, name)
    ]
    errors += [f"{path}: job {name} publishes before {GATE}" for name in sorted(publishing & before)]
    errors += [
        f"{path}: job {name} runs in a rehearsal"
        for name in sorted(publishing & jobs_that_run(jobs, "workflow_dispatch"))
    ]
    for failing in sorted(before | {GATE}):
        ran = publishing & jobs_that_run(jobs, "push", failing)
        errors += [f"{path}: job {name} runs although {failing} failed" for name in sorted(ran)]
    errors += [
        f"{path}: job {name} gives Homebrew users a release candidate"
        for name, job in jobs.items()
        if "homebrew-" in name and job.get("if") != STABLE_ONLY
    ]
    if publishing - jobs_that_run(jobs, "push"):
        errors.append(f"{path}: a publish job does not run in a release")
    for name in sorted(set(VERIFY_JOBS) - set(needs_of(jobs[RELEASE_JOB]))):
        errors.append(f"{path}: {RELEASE_JOB} does not wait for {name}")
    waited = ancestors(jobs, RELEASE_JOB)
    unverified = (name for name in publishing if name.startswith("publish-") and name not in waited)
    errors += [
        f"{path}: {name} publishes a registry that {RELEASE_JOB} does not wait for"
        for name in sorted(unverified)
        if RELEASE_JOB not in ancestors(jobs, name)
    ]
    return len(before) + 1, errors


def check_artifacts(path: str, jobs: Jobs) -> tuple[int, list[str]]:
    """Rule 6; the number of artifact steps comes first."""
    steps, errors = 0, []
    for name, job in jobs.items():
        for step in job.get("steps", []):
            action, inputs = step.get("uses", ""), step.get("with") or {}
            if action.startswith("actions/upload-artifact@"):
                steps += 1
                if inputs.get("retention-days", 0) < RETENTION_DAYS:
                    errors.append(f"{path}: job {name} keeps an artifact for less than {RETENTION_DAYS} days")
            elif action.startswith("actions/download-artifact@"):
                steps += 1
                artifact = str(inputs.get("name") or inputs.get("pattern") or "")
                if changes_something(job) and not GATED_ARTIFACTS.match(artifact):
                    errors.append(
                        f"{path}: job {name} publishes {artifact or 'artifacts'} that the gate did not examine"
                    )
            elif hidden := [value for value in map(str, inputs.values()) if value.startswith(RELEASE_ARTIFACT)]:
                errors.append(f"{path}: job {name} lets {action} upload {hidden[0]}; use actions/upload-artifact")
    return steps, errors


@cache
def overlap(first: str, second: str) -> bool:
    """Whether two patterns, in which `*` stands for any text, can match the same name."""
    if not (first and second):
        return not (first + second).strip("*")
    if "*" in (first[0], second[0]):
        return overlap(first[1:], second) or overlap(first, second[1:])
    return first[0] == second[0] and overlap(first[1:], second[1:])


def artifact_names(jobs: Jobs, actions: tuple[str, ...]) -> list[tuple[str, str]]:
    """The job and the artifact name of each step that uses one of the actions, with `*` for each expression."""
    found = []
    for name, job in jobs.items():
        for step in job.get("steps", []):
            if step.get("uses", "").startswith(actions):
                inputs = step.get("with") or {}
                artifact = str(inputs.get("name") or inputs.get("pattern") or "*")
                found.append((name, EXPRESSION.sub("*", artifact)))
    return found


def check_downloads(root: Path) -> tuple[int, list[str]]:
    """Rule 9; the number of downloads comes first."""
    directory, downloads, errors = root / ".github/workflows", 0, []
    if not (directory / PUBLISH).is_file():
        return 0, []
    publish = yaml.safe_load((directory / PUBLISH).read_text(encoding="utf-8"))["jobs"]
    uploaded = {artifact for _, artifact in artifact_names(publish, ("actions/upload-artifact@",))}
    for file in sorted({*directory.glob("publish*.yaml"), *directory.glob(REHEARSAL)}):
        jobs = yaml.safe_load(file.read_text(encoding="utf-8"))["jobs"]
        for name, artifact in artifact_names(jobs, DOWNLOADERS):
            downloads += 1
            if not any(overlap(artifact, upload) for upload in uploaded):
                errors.append(f".github/workflows/{file.name}: job {name} downloads {artifact}, which no job uploads")
    return downloads, errors


def check_plugins(root: Path) -> tuple[int, list[str]]:
    """The environment of the jobs that publish a plugin package; their number comes first."""
    path = f".github/workflows/{PLUGINS}"
    if not (root / path).is_file():
        return 0, [f"{path} does not exist"]
    jobs = yaml.safe_load((root / path).read_text(encoding="utf-8"))["jobs"]
    publishing = [name for name, job in jobs.items() if (job.get("permissions") or {}).get("id-token") == "write"]
    errors = [
        f"{path}: job {name} publishes outside the `{ENVIRONMENT}` environment"
        for name in publishing
        if jobs[name].get("environment") != ENVIRONMENT
    ]
    return len(publishing), errors or ([] if publishing else [f"{path}: found no publish job"])


def check_rehearsal(root: Path) -> tuple[int, list[str]]:
    """Rule 8; the number of jobs comes first."""
    path = f".github/workflows/{REHEARSAL}"
    if not (root / path).is_file():
        return 0, [f"{path} does not exist"]
    workflow = yaml.safe_load((root / path).read_text(encoding="utf-8"))
    jobs = workflow["jobs"]
    errors = []
    if workflow.get("permissions") != {}:
        errors.append(f"{path}: the workflow level must have `permissions: {{}}`")
    # YAML 1.1 reads the bare key `on` as the boolean True. ~keep
    if set(workflow.get("on", workflow.get(True))) != REHEARSAL_EVENTS:
        errors.append(f"{path}: must start on {' and '.join(sorted(REHEARSAL_EVENTS))} only")
    if ANY_SECRET.search(str(workflow)):
        errors.append(f"{path}: names a secret")
    for name, job in jobs.items():
        errors += [f"{path}: job {name} has `{key}`" for key in ("environment", "uses") if key in job]
        permissions = job.get("permissions")
        if not isinstance(permissions, dict):
            errors.append(f"{path}: job {name} declares no permissions")
            continue
        writes = {(name, scope) for scope, access in permissions.items() if access == "write"}
        errors += [f"{path}: job {name} can write {scope}" for _, scope in sorted(writes - REHEARSAL_WRITES)]
    wanted = {entry.job for entry in rehearsal.REHEARSALS.values() if entry.job}
    errors += [f"{path}: has no job {name}" for name in sorted(wanted - jobs.keys())]
    ignored = jobs.keys() - {"report"} - set(needs_of(jobs.get("report", {})))
    errors += [f"{path}: the report does not wait for {name}" for name in sorted(ignored)]
    return len(jobs), errors


def main(argv: list[str]) -> int:
    """Check every publish workflow and print what was examined."""
    root = Path(argv[1]) if len(argv) > 1 else platforms.ROOT
    files = sorted((root / ".github/workflows").glob("publish*.yaml"))
    job_count = failures = artifact_steps = 0
    errors = []
    for file in files:
        path, text = file.relative_to(root).as_posix(), file.read_text(encoding="utf-8")
        workflow = yaml.safe_load(text)
        job_count += len(workflow["jobs"])
        errors += check_permissions(path, workflow) + check_moved_refs(path, text)
        if file.name == PUBLISH:
            errors += check_triggers(path, workflow)
            failures, problems = check_order(path, workflow["jobs"])
            errors += problems
            artifact_steps, problems = check_artifacts(path, workflow["jobs"])
            errors += problems
    rehearsal_jobs, problems = check_rehearsal(root)
    errors += problems
    plugin_jobs, problems = check_plugins(root)
    errors += problems
    downloads, problems = check_downloads(root)
    errors += problems
    print(
        f"examined {job_count} jobs in {len(files)} publish workflows, simulated {failures} failing jobs, "
        f"checked {artifact_steps} artifact steps, {downloads} downloads, {plugin_jobs} plugin publish jobs "
        f"and {rehearsal_jobs} rehearsal jobs, "
        f"found {len(errors)} errors"
    )
    if not (job_count and failures and artifact_steps and downloads):
        errors.append(f"nothing to examine in {root}/.github/workflows/{PUBLISH}")
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
