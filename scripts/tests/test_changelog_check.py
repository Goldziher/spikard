"""Show that the changelog check passes on the committed changelog and fails on each misplaced entry."""

import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/changelog_check.py"
GUIDE = "https://goldziher.github.io/spikard/migration/v0.x-to-v1.0/"
LINK = f"[Migration]({GUIDE}#the-change)"
VALID = (
    f"### Breaking\n\n- Python 3.12 is the minimum. {LINK}\n\n### Added\n\n- A thing.\n\n### Internal\n\n- A task.\n"
)
OLD = "## [0.17.0] - 2026-01-01\n\n### Removed\n\n- **Breaking:** Python 3.10 is the minimum.\n"


class ChangelogTests(unittest.TestCase):
    """Check a changelog with one valid release and one old release, and vary the unreleased section."""

    def check(self, unreleased: str, tail: str = OLD) -> tuple[int, str]:
        """Run the check over a tree with one migration guide."""
        with tempfile.TemporaryDirectory(prefix="changelog-") as directory:
            root = Path(directory)
            (root / "docs/migration").mkdir(parents=True)
            (root / "docs/migration/v0.x-to-v1.0.md").write_text("# Guide\n\n## The change\n", encoding="utf-8")
            (root / "CHANGELOG.md").write_text(f"# Changelog\n\n{unreleased}\n{tail}", encoding="utf-8")
            return self.run_on(root)

    def run_on(self, root: Path) -> tuple[int, str]:
        """Run the check over a tree."""
        result = subprocess.run(  # noqa: S603
            [sys.executable, str(SCRIPT), "--root", str(root)], capture_output=True, text=True, check=False
        )
        return result.returncode, result.stdout + result.stderr

    def assert_reported(self, section: str, message: str, heading: str = "## [Unreleased]") -> None:
        """Require a failure that carries exactly one problem, the intended one."""
        code, output = self.check(f"{heading}\n\n{section}", "## [Unreleased]\n" if "Unre" not in heading else OLD)
        assert code == 1, output
        assert message in output, output
        assert "\n1 problems\n" in output, output

    def test_the_committed_changelog_passes(self) -> None:
        """The counts show that the sections were read."""
        code, output = self.run_on(ROOT)
        assert code == 0, output
        counts = re.search(r"checked  (\d+) sections, (\d+) headings, (\d+) entries, (\d+) breaking", output)
        assert counts, output
        sections, headings, entries, breaking = map(int, counts.groups())
        assert sections >= 2
        assert headings >= 4
        assert entries >= 12
        assert breaking >= 7

    def test_a_valid_section_passes_and_an_old_release_is_not_checked(self) -> None:
        """Releases before the format keep the form they were published in."""
        code, output = self.check(f"## [Unreleased]\n\n{VALID}")
        assert code == 0, output
        assert "checked  1 sections, 3 headings, 3 entries, 1 breaking" in output, output

    def test_an_unknown_heading_is_reported(self) -> None:
        """Keep a Changelog names such as Removed are unknown here too."""
        for heading in ("Removed", "Dependencies", "breaking", "Breaking changes"):
            with self.subTest(heading=heading):
                self.assert_reported(f"### {heading}\n\n- An entry.\n", f"unknown heading: {heading}")

    def test_a_minimum_version_outside_breaking_is_reported(self) -> None:
        """Every wording that the changelog has used, and those that a contributor is likely to use."""
        entries = (
            "Minimum supported versions raised: Python 3.11, Node.js 22.",
            "Ruby 3.3 or later is required.",
            "The Node package requires Node.js >= 24.",
            "The gem needs Ruby 3.4.",
            "Drop support for PHP 8.2.",
            "Dropped Elixir 1.16 support.",
            "Raise the minimum Go version to 1.27.",
            "The MSRV is Rust 1.99.",
            "The package no longer supports macOS 15.",
            "The Android library requires\n  Android API 26.",
            "Minimum Python version raised to 3.12.",
            "Minimum supported version of Python raised to 3.12",
            "Minimum Node.js version: 24.",
            "Raised the minimum macOS deployment target to 27.",
            "Bumped the minimum versions of Python (3.12) and Ruby (3.4).",
            "Minimum Python: `3.12`.",
            "Bump `requires-python` to 3.12.",
            "`rust-version` is 1.100.",
            "The `engines` field of the Node package says 24.",
            "Raised the PHP floor to 8.4.",
            "Raised the Dart version to 3.14.",
            "Python 3.12+ only.",
            "Dropped Python 3.11.",
        )
        for heading in ("Added", "Changed", "Fixed", "Internal"):
            for entry in entries:
                with self.subTest(heading=heading, entry=entry):
                    self.assert_reported(f"### {heading}\n\n- {entry}\n", "minimum version is not below Breaking")

    def test_a_version_that_is_no_minimum_passes(self) -> None:
        """A new supported version, an upgraded tool and a number that is no version change no minimum."""
        entries = (
            "Wheels for Python 3.15.",
            "Upgraded the Rust dependency `jiff` to 1.",
            "CI runs on Go 1.27.",
            "Python answers a missing required field with 422.",
            "PHP needs no build step. The archive holds 2 files.",
            "Go sends the required header of RFC 9457.",
        )
        for entry in entries:
            with self.subTest(entry=entry):
                code, output = self.check(f"## [Unreleased]\n\n### Changed\n\n- {entry}\n")
                assert code == 0, output

    def test_an_entry_marked_as_breaking_outside_breaking_is_reported(self) -> None:
        """The old form put the word in front of the entry."""
        for marker in ("**Breaking:**", "**Breaking (core):**", "**BREAKING**"):
            with self.subTest(marker=marker):
                self.assert_reported(f"### Changed\n\n- {marker} x.\n", "marked as breaking is not below Breaking")

    def test_an_entry_without_a_heading_is_reported(self) -> None:
        """Prose before the first heading introduces the release and is no entry."""
        self.assert_reported("- An entry.\n", "entry is not below a heading")
        code, output = self.check(f"## [Unreleased]\n\nAn introduction.\n\n{VALID}")
        assert code == 0, output

    def test_headings_out_of_order_or_twice_are_reported(self) -> None:
        """Breaking comes first, because it decides whether a reader can upgrade."""
        self.assert_reported(
            f"### Added\n\n- A thing.\n\n### Breaking\n\n- x. {LINK}\n", "heading must come before Added: Breaking"
        )
        self.assert_reported("### Fixed\n\n- A.\n\n### Fixed\n\n- B.\n", "heading appears twice: Fixed")

    def test_a_breaking_entry_needs_an_existing_migration_section(self) -> None:
        """The link has the address on the site: a relative link is broken in a GitHub release."""
        cases = (
            ("x.", "links no section of a migration guide"),
            (f"x. [Guide]({GUIDE})", "links no section of a migration guide"),
            ("x. [Guide](docs/migration/v0.x-to-v1.0.md#the-change)", "links no section of a migration guide"),
            (f"x. {LINK.replace('v0.x', 'v0.y')}", "links a guide that does not exist"),
            (f"x. {LINK.replace('the-change', 'gone')}", "links a section that does not exist"),
        )
        for entry, message in cases:
            with self.subTest(entry=entry):
                self.assert_reported(f"### Breaking\n\n- {entry}\n", message)

    def test_a_new_release_keeps_the_format(self) -> None:
        """Rolling the unreleased section into a version does not end the check."""
        for version in ("0.18.0", "0.19.0-rc.1", "1.0.0"):
            with self.subTest(version=version):
                self.assert_reported(
                    "### Removed\n\n- An entry.\n", "unknown heading: Removed", f"## [{version}] - 2026-02-02"
                )

    def test_code_and_comments_are_no_headings_and_no_entries(self) -> None:
        """A shell comment in a code block looks like a heading."""
        section = "### Added\n\n- A task:\n\n  ```sh\n### not a heading\n- not an entry\n  ```\n<!--\n- hidden\n-->\n"
        code, output = self.check(f"## [Unreleased]\n\n{section}")
        assert code == 0, output
        assert "1 headings, 1 entries" in output, output

    def test_a_changelog_without_entries_is_no_success(self) -> None:
        """An empty match must not look like a pass."""
        code, output = self.check("## [Unreleased]\n")
        assert code == 2, output
        code, output = self.check("")
        assert code == 1, output
        assert "no section [Unreleased]" in output, output


if __name__ == "__main__":
    unittest.main()
