"""Show that the docs claims check passes on the committed pages and fails on each false claim."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/docs_claims_check.py"
BLOB = "https://github.com/Goldziher/spikard/blob/main"
ISSUE = "[#1](https://github.com/Goldziher/spikard/issues/1)"


class DocsClaimsTests(unittest.TestCase):
    """Build a minimal tree that passes, then break one claim per case."""

    def setUp(self) -> None:
        """Write three valid pages and the files they cite."""
        directory = tempfile.TemporaryDirectory(prefix="docs-claims-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("crates/spikard-node/package.json", "{}")
        self.write("crates/spikard-http/tests/routing.rs", "")
        self.write("packages/python/pyproject.toml", "")
        self.write("docs/adr/0027.md", "# Policy\n\n## The rule\n")
        self.write(
            "docs/concepts/versioning.md", "Node: `crates/spikard-node/package.json`. [ADR](../adr/0027.md#the-rule)\n"
        )
        self.write("docs/features.md", f"- Routing: [test]({BLOB}/crates/spikard-http/tests/routing.rs)\n")
        self.write(
            "docs/roadmap.md",
            f"[ADR](adr/0027.md)\n\n| Item | Status | Tracking |\n| --- | --- | --- |\n| Cache | Planned | {ISSUE} |\n",
        )

    def write(self, name: str, text: str) -> None:
        """Write one file of the fixture tree."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def append(self, name: str, text: str) -> None:
        """Append to one file of the fixture tree."""
        self.write(name, (self.root / name).read_text(encoding="utf-8") + text)

    def check(self, root: Path) -> tuple[int, str]:
        """Run the check over a tree."""
        result = subprocess.run(  # noqa: S603
            [sys.executable, str(SCRIPT), "--root", str(root)], capture_output=True, text=True, check=False
        )
        return result.returncode, result.stdout + result.stderr

    def assert_reported(self, message: str) -> None:
        """Require a failure that carries exactly one problem, the intended one."""
        code, output = self.check(self.root)
        assert code == 1, output
        assert message in output
        assert "\n1 problems in 3 pages" in output

    def test_committed_pages_pass(self) -> None:
        """The real pages hold, and the check examined a plausible number of claims."""
        code, output = self.check(ROOT)
        assert code == 0, output
        assert "0 problems in 3 pages" in output

    def test_valid_tree_passes(self) -> None:
        """The fixture tree is valid before a case breaks it."""
        code, output = self.check(self.root)
        assert code == 0, output

    def test_missing_cited_path_fails(self) -> None:
        """The manifest path the old versioning page cited is reported."""
        self.append("docs/concepts/versioning.md", "- `packages/typescript/package.json`\n")
        self.assert_reported("cited path does not exist: packages/typescript/package.json")

    def test_missing_link_target_fails(self) -> None:
        """A dead relative link is reported."""
        self.append("docs/concepts/versioning.md", "[gone](../adr/9999.md)\n")
        self.assert_reported("link target does not exist: ../adr/9999.md")

    def test_missing_anchor_fails(self) -> None:
        """A link to a heading that does not exist is reported."""
        self.append("docs/concepts/versioning.md", "[gone](../adr/0027.md#no-such-rule)\n")
        self.assert_reported("link anchor does not exist: ../adr/0027.md#no-such-rule")

    def test_feature_without_evidence_fails(self) -> None:
        """A feature with no link is reported."""
        self.append("docs/features.md", "- Auto-reload\n")
        self.assert_reported("no test, example, guide or reference link: Auto-reload")

    def test_feature_with_issue_link_only_fails(self) -> None:
        """An issue is not evidence that a feature works."""
        self.append("docs/features.md", f"- Auto-reload: {ISSUE}\n")
        self.assert_reported("no test, example, guide or reference link: Auto-reload")

    def test_roadmap_row_without_status_fails(self) -> None:
        """A row with no status is reported."""
        self.append("docs/roadmap.md", f"| Storage | Soon | {ISSUE} |\n")
        self.assert_reported("no status: Storage")

    def test_roadmap_row_without_issue_fails(self) -> None:
        """A row with no issue link is reported."""
        self.append("docs/roadmap.md", "| Storage | Planned | none |\n")
        self.assert_reported("no issue link: Storage")

    def test_shipped_crate_that_does_not_exist_fails(self) -> None:
        """A shipped row that names an absent crate is reported."""
        self.append("docs/roadmap.md", f"| `spikard-storage` | Shipped | {ISSUE} |\n")
        self.assert_reported("shipped crate does not exist: spikard-storage")

    def test_page_with_nothing_to_check_fails(self) -> None:
        """A page without a single feature exits with its own status."""
        self.write("docs/features.md", "[ADR](adr/0027.md)\n")
        code, output = self.check(self.root)
        assert code == 2, output
        assert "a page had nothing to check" in output


if __name__ == "__main__":
    unittest.main()
