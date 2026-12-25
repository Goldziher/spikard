"""Open one GitHub issue for each advisory in a cargo-deny log that no open issue names.

usage: file_advisory_issues.py <deny.log>

Needs `gh` with a token that can write issues, and GITHUB_REPOSITORY and RUN_URL in the environment.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

# cargo-deny prints this note only for an advisory it reports. A bare ID also appears when an ignore entry in
# deny.toml matches nothing. ~keep
ADVISORY = re.compile(r"\bID: (RUSTSEC-\d{4}-\d{4})\b")
LABELS = ("type: fix", "priority: p0", "area: security", "area: core", "rust")
MILESTONE = "v1.0.0"
BODY = """\
## Problem

The scheduled `mise run rust:deny` reports [{advisory}](https://rustsec.org/advisories/{advisory}.html): {run_url}

## Proposed change

Update the affected crate. When no fixed release exists, add an ignore entry to `deny.toml` with a reason and a \
review date.

## Acceptance criteria

- [ ] `mise run rust:deny` on `main` no longer reports {advisory}.

## References

- ADR 0030, ADR 0036
"""


def reported(log: str) -> list[str]:
    """The IDs of the advisories cargo-deny reported, each once."""
    return sorted(set(ADVISORY.findall(log)))


def gh(*arguments: str) -> str:
    """Run gh and return its output; a failure raises, so the step fails."""
    executable = shutil.which("gh")
    if executable is None:
        message = "gh is not on PATH"
        raise FileNotFoundError(message)
    return subprocess.run([executable, *arguments], check=True, stdout=subprocess.PIPE, text=True).stdout


def open_issue(repository: str, advisory: str) -> int | None:
    """The number of an open issue whose title names the advisory."""
    query = ("--state", "open", "--search", f'"{advisory}" in:title', "--json", "number,title")
    issues = json.loads(gh("issue", "list", "--repo", repository, *query))
    return next((issue["number"] for issue in issues if advisory in issue["title"]), None)


def main(argv: list[str]) -> int:
    """File the missing issues."""
    repository, run_url, log = os.environ["GITHUB_REPOSITORY"], os.environ["RUN_URL"], Path(argv[1])
    # The log is missing when a step before cargo-deny failed. ~keep
    advisories = reported(log.read_text(encoding="utf-8")) if log.exists() else []
    if not advisories:
        print("::notice::The run failed without reporting an advisory; no issue filed")
    for advisory in advisories:
        number = open_issue(repository, advisory)
        if number is not None:
            print(f"{advisory}: issue #{number} is already open")
            continue
        labels = [argument for label in LABELS for argument in ("--label", label)]
        text = ("--title", f"fix(core): resolve {advisory}", "--body", BODY.format(advisory=advisory, run_url=run_url))
        print(f"{advisory}: {gh('issue', 'create', '--repo', repository, *text, '--milestone', MILESTONE, *labels)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
