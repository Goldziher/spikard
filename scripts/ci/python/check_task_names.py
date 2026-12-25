"""Check that every `mise run <task>` in the contributor docs names a task mise lists.

usage: check_task_names.py [file ...]

Without arguments it reads CONTRIBUTING.md, README.md and its template, and every Markdown file under .ai-rulez/,
the source of AGENTS.md. AGENTS.md itself is not committed; it is read as well when a checkout has generated it.

Exits 1 when a task is unknown, and when a file or the .ai-rulez/ tree names no task, so that a moved file or a
broken pattern cannot pass silently.
"""

from __future__ import annotations

import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
DOCUMENTS = ("CONTRIBUTING.md", "README.md", "templates/readme/root.md")
RULES = ".ai-rulez"
GENERATED = "AGENTS.md"
# The shared rules in AGENTS.md also name tasks of the polyrepo root, which this repository does not define. ~keep
POLYREPO_TASKS = frozenset({"worktree:add", "worktree:remove"})
# A placeholder such as `mise run <task>` starts with no letter and does not match. ~keep
REFERENCE = re.compile(r"\bmise run\s+[\"']?([a-z][\w-]*(?::[\w-]+)*)")


def references(text: str) -> list[tuple[int, str]]:
    """The line number and task name of every `mise run <task>`."""
    return [(text.count("\n", 0, match.start()) + 1, match[1]) for match in REFERENCE.finditer(text)]


def task_names(listing: str) -> set[str]:
    """The names and aliases in the output of `mise tasks ls --json`."""
    return {name for task in json.loads(listing) for name in (task["name"], *task["aliases"])}


def known_tasks() -> set[str]:
    """Ask mise for the tasks of this repository, without those of the user's global config."""
    executable = shutil.which("mise")
    if executable is None:
        message = "mise is not on PATH"
        raise FileNotFoundError(message)
    command = [executable, "tasks", "ls", "--json", "--hidden", "--no-global"]
    return task_names(subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout)


def default_groups(root: Path) -> dict[str, list[Path]]:
    """The files to read, grouped by what must name at least one task."""
    groups = {name: [root / name] for name in DOCUMENTS}
    groups[RULES] = sorted((root / RULES).rglob("*.md"))
    if (root / GENERATED).exists():
        groups[GENERATED] = [root / GENERATED]
    return groups


def check(groups: dict[str, list[Path]], known: set[str]) -> tuple[int, list[str]]:
    """The number of references read, and one error for each unknown task and each group without a reference."""
    total = 0
    errors = []
    for name, files in groups.items():
        found = [(file, line, task) for file in files for line, task in references(file.read_text(encoding="utf-8"))]
        total += len(found)
        if not found:
            errors.append(f"{name}: names no mise task; the check examined nothing there")
        errors += [
            f"{file}:{line}: mise has no task {task}"
            for file, line, task in found
            if task not in known and task not in POLYREPO_TASKS
        ]
    return total, errors


def main(argv: list[str]) -> int:
    """Check the files and print what was examined."""
    groups = {name: [Path(name)] for name in argv[1:]} or default_groups(ROOT)
    known = known_tasks()
    total, errors = check(groups, known)
    files = sum(len(paths) for paths in groups.values())
    print(f"examined {total} task references in {files} files against {len(known)} tasks, found {len(errors)} errors")
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
