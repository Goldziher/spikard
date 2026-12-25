"""Tests for the check that the contributor docs name existing mise tasks."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import check_task_names  # noqa: E402

KNOWN = {"build", "rust:build", "test-apps:kotlin_android"}


def run_check(text: str) -> tuple[int, list[str]]:
    """Check one document against KNOWN; its path is replaced by `doc.md` in the errors."""
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "doc.md"
        path.write_text(text, encoding="utf-8")
        total, errors = check_task_names.check({"doc.md": [path]}, KNOWN)
        return total, [error.replace(str(path), "doc.md") for error in errors]


class CheckTaskNamesTests(unittest.TestCase):
    """Run the check on sample documents."""

    def test_accepts_known_tasks(self) -> None:
        """Inline code, code blocks, quotes, arguments and trailing punctuation are all read."""
        text = 'Run `mise run build`, mise run rust:build.\n\n    mise run "test-apps:kotlin_android" --flag\n'
        assert run_check(text) == (3, [])

    def test_rejects_an_unknown_task_with_its_line(self) -> None:
        """The task names CONTRIBUTING.md used before they were corrected fail."""
        assert run_check("`mise run build`\n\nmise run build:rust # comment\nmise run test:js\n") == (
            3,
            ["doc.md:3: mise has no task build:rust", "doc.md:4: mise has no task test:js"],
        )

    def test_finds_a_reference_that_wraps_over_a_line(self) -> None:
        """A line break between the command and the task does not hide it."""
        assert run_check("Use `mise run\nmissing` first.\n") == (1, ["doc.md:1: mise has no task missing"])

    def test_ignores_a_placeholder(self) -> None:
        """`<task>` is no task name."""
        assert run_check("`mise run <task>` and `mise run build`\n") == (1, [])

    def test_accepts_the_polyrepo_tasks(self) -> None:
        """AGENTS.md names tasks of the polyrepo root."""
        assert run_check("`mise run worktree:add <repo> <branch>`\n") == (1, [])

    def test_fails_when_a_document_names_no_task(self) -> None:
        """A document without a reference was not checked."""
        total, errors = run_check("No commands here.\n")
        assert (total, len(errors)) == (0, 1)

    def test_reads_names_and_aliases(self) -> None:
        """An alias is a valid task name."""
        listing = json.dumps([{"name": "build", "aliases": ["build:core"]}, {"name": "test", "aliases": []}])
        assert check_task_names.task_names(listing) == {"build", "build:core", "test"}

    def test_reads_every_documented_source(self) -> None:
        """The default files exist, and a generated AGENTS.md is included only when it is there."""
        groups = check_task_names.default_groups(ROOT)
        assert {*check_task_names.DOCUMENTS, check_task_names.RULES} <= set(groups)
        assert all(path.is_file() for paths in groups.values() for path in paths)
        assert (check_task_names.GENERATED in groups) == (ROOT / check_task_names.GENERATED).exists()


if __name__ == "__main__":
    unittest.main()
