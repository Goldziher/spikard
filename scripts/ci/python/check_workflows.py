"""Check the policies every GitHub Actions workflow in this repository follows.

1. Every `uses:` names a 40-character commit SHA with a trailing version comment. Local actions (`./…`) are
   exempt; a `docker://` image needs a sha256 digest.
2. Every job that runs on a runner has `timeout-minutes`.
3. Every workflow with a `ci-ok` job runs on every pull request (no `paths` or `branches-ignore` filter on the
   trigger), and that job runs `always()` and needs every other job.
4. Each workflow in REQUIRED_AGGREGATES exists and has a `ci-ok` job.
5. No `run:` script contains an `inputs` expression: GitHub pastes the value into the script, where the shell runs
   it. Pass it through `env:`.
6. No job of a workflow that a pull request starts, or that has a `ci-ok` job, may run for more than 60 minutes,
   whatever leg of its matrix runs.
7. Every workflow declares `permissions` at its top level, and grants no write there. A job that writes says so itself.

usage: check_workflows.py [repository-root]

Exits 1 when a policy is broken and when nothing was examined, so a moved directory cannot pass silently.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

import yaml

AGGREGATE_JOB = "ci-ok"
# The ruleset on main requires the aggregate of each of these; a missing one leaves every pull request pending. ~keep
REQUIRED_AGGREGATES = tuple(
    f".github/workflows/{name}" for name in ("ci-bindings.yaml", "ci-rust.yaml", "ci-validate.yaml")
)
SHA_PIN = re.compile(r"[^@\s]+@[0-9a-f]{40}")
DIGEST_PIN = re.compile(r"docker://[^@\s]+@sha256:[0-9a-f]{64}")
VERSION_COMMENT = re.compile(r"\s#\s*v?\d+(\.\d+)*\b")
INPUT_EXPRESSION = re.compile(r"\$\{\{[^}]*\b(?:inputs|github\.event\.client_payload)\b[^}]*\}\}")
MAX_CI_MINUTES = 60
PATH_FILTERS = ("paths", "paths-ignore", "branches-ignore")
PULL_REQUEST_TRIGGERS = {"pull_request", "pull_request_target"}


def workflow_files(root: Path) -> list[Path]:
    """Every workflow and local action file under .github."""
    github = root / ".github"
    found = [*github.glob("workflows/*.yml"), *github.glob("workflows/*.yaml")]
    found += [*github.glob("actions/**/action.yml"), *github.glob("actions/**/action.yaml")]
    return sorted(found)


def scalars_under(node: yaml.Node | None, wanted: str) -> list[yaml.ScalarNode]:
    """Every scalar under a key with the given name, whatever YAML style it is written in."""
    if isinstance(node, yaml.SequenceNode):
        return [found for item in node.value for found in scalars_under(item, wanted)]
    if not isinstance(node, yaml.MappingNode):
        return []
    found = []
    for key, value in node.value:
        if key.value == wanted and isinstance(value, yaml.ScalarNode):
            found.append(value)
        else:
            found += scalars_under(value, wanted)
    return found


def pin_error(reference: str, line: str) -> str | None:
    """Why a reference is not pinned, or None when it is."""
    if reference.startswith("./"):
        return None
    if reference.startswith("docker://"):
        return None if DIGEST_PIN.fullmatch(reference) else f"{reference} is not pinned to a sha256 digest"
    if not SHA_PIN.fullmatch(reference):
        return f"{reference} is not pinned to a 40-character commit SHA"
    if not VERSION_COMMENT.search(line):
        return f"{reference} has no trailing version comment, which Dependabot reads"
    return None


def check_pins(path: str, text: str) -> tuple[int, list[str]]:
    """The number of `uses:` lines in a file, and one error for each that is not pinned."""
    lines = text.splitlines()
    nodes = scalars_under(yaml.compose(text, Loader=yaml.SafeLoader), "uses")
    errors = []
    for node in nodes:
        number = node.start_mark.line
        problem = pin_error(node.value, lines[number])
        if problem:
            errors.append(f"{path}:{number + 1}: {problem}")
    return len(nodes), errors


def check_run_scripts(path: str, text: str) -> tuple[int, list[str]]:
    """The number of `run:` scripts in a file, and one error for each that contains an input."""
    nodes = scalars_under(yaml.compose(text, Loader=yaml.SafeLoader), "run")
    errors = [
        f"{path}:{node.start_mark.line + 1}: {found[0]} is pasted into a run script; pass it through env"
        for node in nodes
        if (found := INPUT_EXPRESSION.search(node.value))
    ]
    return len(nodes), errors


def check_timeouts(path: str, jobs: dict) -> list[str]:
    """One error for each job on a runner without a limit."""
    # A job that calls a reusable workflow cannot set timeout-minutes. ~keep
    return [
        f"{path}: job {name} has no timeout-minutes"
        for name, job in jobs.items()
        if "uses" not in job and "timeout-minutes" not in job
    ]


def check_workflow_permissions(path: str, workflow: dict) -> list[str]:
    """One error when a job without its own permissions could write."""
    permissions = workflow.get("permissions")
    if not isinstance(permissions, dict):
        return [f"{path}: the workflow must declare its permissions as a mapping, found {permissions!r}"]
    return [
        f"{path}: the workflow grants {scope}: write to every job; grant it to the job that needs it"
        for scope, access in permissions.items()
        if access == "write"
    ]


def check_limits(path: str, jobs: dict) -> list[str]:
    """One error for each limit above the maximum, read from the job, its expression and the legs of its matrix."""
    errors = []
    for name, job in jobs.items():
        matrix = job.get("strategy", {}).get("matrix", {})
        legs = matrix.get("include", []) if isinstance(matrix, dict) else []
        limits = [job.get("timeout-minutes", ""), *(leg.get("timeout-minutes", "") for leg in legs)]
        highest = max((int(number) for limit in limits for number in re.findall(r"\d+", str(limit))), default=0)
        if highest > MAX_CI_MINUTES:
            errors.append(f"{path}: job {name} may run for {highest} minutes; the maximum is {MAX_CI_MINUTES}")
    return errors


def as_list(value: object) -> list:
    """Return a scalar-or-list YAML value as a list."""
    return value if isinstance(value, list) else [value] if value else []


def triggers_of(workflow: dict) -> object:
    """The events that start a workflow."""
    # YAML 1.1 reads the bare key `on` as the boolean True. ~keep
    return workflow.get("on", workflow.get(True))


def runs_on_pull_requests(workflow: dict) -> bool:
    """Whether a pull request starts the workflow."""
    triggers = triggers_of(workflow)
    events = triggers if isinstance(triggers, dict) else as_list(triggers)
    return not PULL_REQUEST_TRIGGERS.isdisjoint(events)


def check_aggregate(path: str, workflow: dict) -> list[str]:
    """One error for each way a pull request could miss the aggregate or a job could escape it."""
    jobs = workflow["jobs"]
    aggregate = jobs[AGGREGATE_JOB]
    triggers = triggers_of(workflow)
    errors = []
    if "pull_request" not in triggers:
        errors.append(f"{path}: {AGGREGATE_JOB} needs a pull_request trigger")
    elif isinstance(triggers, dict):
        errors += [
            f"{path}: pull_request has a {key} filter, so {AGGREGATE_JOB} reports nothing on the pull requests it skips"
            for key in PATH_FILTERS
            if key in (triggers["pull_request"] or {})
        ]
    if "always()" not in str(aggregate.get("if", "")):
        errors.append(f"{path}: {AGGREGATE_JOB} must run with if: always()")
    missing = sorted(set(jobs) - {AGGREGATE_JOB} - set(as_list(aggregate.get("needs"))))
    if missing:
        errors.append(f"{path}: {AGGREGATE_JOB} does not need {', '.join(missing)}")
    return errors


def check_required(aggregates: set[str], paths: set[str]) -> list[str]:
    """One error for each workflow that must have an aggregate and is missing or has none."""
    return [
        f"{path}: has no {AGGREGATE_JOB} job" if path in paths else f"{path}: required workflow not found"
        for path in REQUIRED_AGGREGATES
        if path not in aggregates
    ]


def main(argv: list[str]) -> int:
    """Check every workflow file and print what was examined."""
    root = Path(argv[1]) if len(argv) > 1 else Path.cwd()
    files = workflow_files(root)
    uses = scripts = jobs_seen = 0
    paths: set[str] = set()
    aggregates: set[str] = set()
    errors = []
    for file in files:
        path, text = file.relative_to(root).as_posix(), file.read_text(encoding="utf-8")
        paths.add(path)
        count, problems = check_pins(path, text)
        uses += count
        errors += problems
        count, problems = check_run_scripts(path, text)
        scripts += count
        errors += problems
        workflow = yaml.safe_load(text)
        jobs = workflow.get("jobs", {})
        jobs_seen += len(jobs)
        errors += check_timeouts(path, jobs)
        # A local action has no permissions of its own. ~keep
        if jobs:
            errors += check_workflow_permissions(path, workflow)
        if AGGREGATE_JOB in jobs:
            aggregates.add(path)
            errors += check_aggregate(path, workflow)
        if AGGREGATE_JOB in jobs or (jobs and runs_on_pull_requests(workflow)):
            errors += check_limits(path, jobs)
    errors += check_required(aggregates, paths)
    print(
        f"examined {uses} uses: lines, {scripts} run: scripts, {jobs_seen} jobs and {len(aggregates)} {AGGREGATE_JOB} jobs "
        f"in {len(files)} files, "
        f"found {len(errors)} errors"
    )
    if not uses:
        errors.append(f"no uses: line found under {root}/.github; the check examined nothing")
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
