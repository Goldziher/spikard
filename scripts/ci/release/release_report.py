"""Fail unless every job of the published-package workflow ran and succeeded.

Reads from the environment:
  NEEDS       the `needs` context as JSON
  REGISTRIES  the registries this run checks, as a JSON list; the jobs of any other registry may be skipped

A skipped job counts as a failure otherwise: it is skipped when its registry does not serve the version. Writes the
names to GITHUB_OUTPUT as `failed`.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

import platforms

# Jobs that need a registry besides its test job. ~keep
EXTRA_JOBS = {"link-go": "go", "resolve-scaffolds": "crates"}


def excused_jobs(registries: list[str], matrix: platforms.Matrix) -> set[str]:
    """The jobs of the registries this run was not asked to check."""
    tests = {entry.test_job: key for key, entry in matrix.registries.items() if entry.test_job}
    return {job for job, key in (tests | EXTRA_JOBS).items() if key not in registries}


def unsuccessful(needs: dict[str, dict], excused: set[str]) -> list[str]:
    """`name: result` for every job that did not succeed, except a skipped job that is excused."""
    return [
        f"{name}: {job['result']}"
        for name, job in needs.items()
        if job["result"] != "success" and not (name in excused and job["result"] == "skipped")
    ]


def main() -> int:
    """Print every result and fail when a job did not succeed or nothing was checked."""
    needs = json.loads(os.environ["NEEDS"])
    registries = json.loads(os.environ.get("REGISTRIES") or "[]")
    for name, job in needs.items():
        print(f"{name}: {job['result']}")
    failed = unsuccessful(needs, excused_jobs(registries, platforms.load()))
    if not needs:
        failed.append("no job is listed in needs")
    if not registries:
        failed.append("no registry was selected")
    print(f"checked {len(needs)} jobs for {len(registries)} registries, {len(failed)} did not succeed")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with Path(output).open("a", encoding="utf-8") as file:
            file.write(f"failed={', '.join(failed)}\n")
    for problem in failed:
        print(f"::error::{problem}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
