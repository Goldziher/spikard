"""Fail unless every job of the published-package workflow ran and succeeded.

Reads the `needs` context as JSON from the NEEDS environment variable. A skipped job counts as a failure: it is
skipped when its registry does not serve the version. Writes the names to GITHUB_OUTPUT as `failed`.
"""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path


def unsuccessful(needs: dict[str, dict]) -> list[str]:
    """`name: result` for every job that did not succeed."""
    return [f"{name}: {job['result']}" for name, job in needs.items() if job["result"] != "success"]


def main() -> int:
    """Print every result and fail when a job did not succeed or none was listed."""
    needs = json.loads(os.environ["NEEDS"])
    for name, job in needs.items():
        print(f"{name}: {job['result']}")
    failed = unsuccessful(needs) if needs else ["no job is listed in needs"]
    print(f"checked {len(needs)} jobs, {len(failed)} did not succeed")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with Path(output).open("a", encoding="utf-8") as file:
            file.write(f"failed={', '.join(failed)}\n")
    for problem in failed:
        print(f"::error::{problem}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
