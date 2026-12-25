"""Decide which version publish.yaml builds, and refuse a tag that must not be released.

usage: release_plan.py [--wait-minutes 60] [repository-root]

A tag push is refused unless the tag is `v` plus the version in Cargo.toml, its commit is on `origin/main`, a ruleset
keeps published tags where they are (tag_protection.py), and each check in REQUIRED_CHECKS succeeded on that commit. A check that is still running is waited for. Any other event is a
rehearsal: it builds the version in Cargo.toml and publishes nothing. Both need release notes: see changelog.py.

Reads GITHUB_EVENT_NAME, GITHUB_REF, GITHUB_REPOSITORY, GITHUB_SHA and GH_TOKEN. Writes `version`, `tag`, `npm_tag`,
`npm_tag_wasm`, `prerelease` and `versions` to GITHUB_OUTPUT. `versions` is a JSON object with the version each binding
publishes: see tier_versions.py.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from collections.abc import Callable

import changelog
import platforms
import tag_protection
import tier_versions
import verify_registries

REQUIRED_CHECKS = ("ci-ok (bindings)", "ci-ok (codegen)", "ci-ok (rust)", "ci-ok (validate)")
# These move to REQUIRED_CHECKS when the ruleset on main requires them (ADR 0040). ~keep
TRIAL_CHECKS = ("ci-ok (bench)",)
MAIN_BRANCH = "origin/main"
PAGE_SIZE = 100
POLL_SECONDS = 60
DEFAULT_WAIT_MINUTES = 60


class PlanError(RuntimeError):
    """The tag must not be released."""


def workspace_version(root: Path) -> str:
    """The version every crate and package of the workspace carries."""
    version = changelog.workspace_version(root)
    if not platforms.VERSION.fullmatch(version):
        raise PlanError(f"the version in Cargo.toml must look like 1.2.3 or 1.2.3-rc.4, not {version}")
    return version


def npm_tag(version: str) -> str:
    """The npm dist-tag of a version."""
    return "next" if "-" in version else "latest"


def outputs(version: str, root: Path = platforms.ROOT) -> dict[str, str]:
    """What the jobs need to know about the version."""
    versions = tier_versions.published_versions(version, root)
    return {
        "version": version,
        "tag": f"v{version}",
        "preview_version": platforms.preview_version(version),
        "npm_tag": npm_tag(version),
        "npm_tag_wasm": npm_tag(versions["wasm"]),
        "prerelease": str("-" in version).lower(),
        "versions": json.dumps(versions),
    }


def is_on_main(root: Path, commit: str) -> bool:
    """Whether the commit is reachable from the main branch."""
    command = ["git", "-C", str(root), "merge-base", "--is-ancestor", commit, MAIN_BRANCH]
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode not in (0, 1):
        raise PlanError(f"cannot compare {commit} with {MAIN_BRANCH}: {result.stderr.strip()}")
    return result.returncode == 0


def check_states(runs: list[dict]) -> dict[str, str]:
    """The state of each required check, from its newest run: `success`, `pending`, `missing` or a failure."""
    states = {}
    for name in REQUIRED_CHECKS:
        matching = [run for run in runs if run["name"] == name]
        if not matching:
            states[name] = "missing"
            continue
        newest = max(matching, key=lambda run: run["id"])
        states[name] = newest["conclusion"] if newest["status"] == "completed" else "pending"
    return states


def fetch_check_runs(get: verify_registries.Fetch, repository: str, commit: str) -> list[dict]:
    """Every check run of a commit."""
    runs: list[dict] = []
    page = 1
    while True:
        url = f"{verify_registries.GITHUB_API}/repos/{repository}/commits/{commit}/check-runs"
        body = verify_registries.fetch_json(get, f"{url}?per_page={PAGE_SIZE}&page={page}")
        if body is None:
            raise PlanError(f"GitHub does not know the commit {commit}")
        runs += body["check_runs"]
        if len(body["check_runs"]) < PAGE_SIZE:
            return runs
        page += 1


def wait_for_checks(read: Callable[[], list[dict]], wait_seconds: float) -> None:
    """Return when every required check succeeded; raise when one failed or the wait is over."""
    deadline = time.monotonic() + wait_seconds
    while True:
        states = check_states(read())
        print("required checks: " + ", ".join(f"{name}: {state}" for name, state in states.items()), flush=True)
        failed = [name for name, state in states.items() if state not in {"success", "pending", "missing"}]
        if failed:
            hint = "; CI was cancelled, so re-run it on this commit" if "cancelled" in states.values() else ""
            raise PlanError(f"required checks did not succeed on the tagged commit: {', '.join(failed)}{hint}")
        waiting = [f"{name} is {state}" for name, state in states.items() if state != "success"]
        if not waiting:
            return
        if time.monotonic() + POLL_SECONDS > deadline:
            raise PlanError(f"required checks are not green on the tagged commit: {', '.join(waiting)}")
        time.sleep(POLL_SECONDS)


def check_tag(root: Path, version: str, wait_seconds: float) -> None:
    """Raise unless the pushed tag may be released."""
    ref, commit = os.environ["GITHUB_REF"], os.environ["GITHUB_SHA"]
    if ref != f"refs/tags/v{version}":
        raise PlanError(f"{ref} does not match the version in Cargo.toml, {version}")
    if not is_on_main(root, commit):
        raise PlanError(f"the tagged commit {commit} is not on {MAIN_BRANCH}")
    repository = os.environ["GITHUB_REPOSITORY"]
    if missing := tag_protection.missing_rules(verify_registries.fetch, repository):
        guide = "docs/contributing/releasing.md, Protect the tags"
        raise PlanError(f"no tag ruleset forbids the {', '.join(missing)}; see {guide}")
    wait_for_checks(lambda: fetch_check_runs(verify_registries.fetch, repository, commit), wait_seconds)


def main(argv: list[str]) -> int:
    """Check the event and write the outputs."""
    parser = argparse.ArgumentParser(description="Plan a release run.")
    parser.add_argument("root", nargs="?", type=Path, default=platforms.ROOT)
    parser.add_argument("--wait-minutes", type=float, default=DEFAULT_WAIT_MINUTES)
    arguments = parser.parse_args(argv)
    release = os.environ["GITHUB_EVENT_NAME"] == "push"
    try:
        version = workspace_version(arguments.root)
        notes = changelog.release_notes(arguments.root, version)
        print(f"release notes of {version}: {len(notes.splitlines())} lines")
        if release:
            check_tag(arguments.root, version, arguments.wait_minutes * 60)
        plan = outputs(version, arguments.root)
    except (
        PlanError,
        platforms.PlatformError,
        tier_versions.TierError,
        changelog.ChangelogError,
        verify_registries.RegistryError,
    ) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(f"{'release' if release else 'rehearsal, nothing is published'}: {json.dumps(plan)}")
    for name, value in plan.items():
        verify_registries.write_output(name, value)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
