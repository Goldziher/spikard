"""Decide whether the jobs a `ci-ok` job needs let a pull request merge.

The workflow's `changes` job has one output for each job it filters, named after the job and set to "true" or
"false". A job passes when it succeeded, or when it was skipped and `changes` reported "false" for it. Anything
else fails: a failure, a cancellation, a timeout, and a skip that the path filter does not explain.

Reads the `needs` context as JSON from the NEEDS environment variable.
"""

from __future__ import annotations

import json
import os
import sys

FILTER_JOB = "changes"


def blocking(needs: dict[str, dict]) -> list[str]:
    """One message for each job that must stop the merge; empty when all of them pass."""
    if FILTER_JOB not in needs:
        return [f"{FILTER_JOB} is not in needs"]
    if len(needs) == 1:
        return [f"needs lists no job besides {FILTER_JOB}"]
    filters = needs[FILTER_JOB].get("outputs") or {}
    problems = []
    for name, job in needs.items():
        result = job["result"]
        if result == "success":
            continue
        if result == "skipped" and name != FILTER_JOB:
            if filters.get(name) == "false":
                continue
            problems.append(f"{name} was skipped, but {FILTER_JOB} reported {filters.get(name)!r} for it")
        else:
            problems.append(f"{name}: {result}")
    return problems


def main() -> int:
    """Print every job's result and fail when one blocks the merge."""
    needs = json.loads(os.environ["NEEDS"])
    for name, job in needs.items():
        print(f"{name}: {job['result']}")
    problems = blocking(needs)
    for problem in problems:
        print(f"::error::{problem}", file=sys.stderr)
    print(f"checked {len(needs)} jobs, {len(problems)} block the merge")
    return 1 if problems else 0


if __name__ == "__main__":
    raise SystemExit(main())
