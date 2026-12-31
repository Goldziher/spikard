"""Tests of scripts/ci/release/php_library.py."""

from __future__ import annotations

import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))

import php_library  # noqa: E402


class PhpLibraryTests(unittest.TestCase):
    """Build the package and push it to a repository on disk."""

    def setUp(self) -> None:
        """Make a directory that the test removes."""
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)

    def remote(self) -> Path:
        """Make an empty bare repository."""
        remote = self.directory / "remote.git"
        php_library.git(self.directory, "init", "--quiet", "--bare", str(remote))
        return remote

    def test_the_package_holds_the_sources_and_requires_the_same_extension(self) -> None:
        """The package holds the library and pins the extension."""
        package = self.directory / "package"
        php_library.build(ROOT, "1.2.3-rc.1", package)

        files = sorted(path.relative_to(package).as_posix() for path in package.rglob("*") if path.is_file())
        assert files == ["LICENSE", "README.md", "composer.json", "src/App.php"]
        manifest = json.loads((package / "composer.json").read_text(encoding="utf-8"))
        assert manifest["name"] == "goldziher/spikard-app"
        assert manifest["type"] == "library"
        assert manifest["require"]["ext-spikard_php"] == "1.2.3-rc.1"
        assert manifest["autoload"] == {"psr-4": {"Spikard\\": "src/"}}
        assert "config" not in manifest
        assert "class `Spikard\\App`" in (package / "README.md").read_text(encoding="utf-8")

    def test_a_directory_with_files_is_refused(self) -> None:
        """The output directory must be empty."""
        (self.directory / "kept").write_text("", encoding="utf-8")
        with self.assertRaises(php_library.LibraryError):  # noqa: PT027
            php_library.build(ROOT, "1.2.3", self.directory)

    def test_a_manifest_without_the_extension_is_refused(self) -> None:
        """A manifest that does not require the extension is not published."""
        with self.assertRaises(php_library.LibraryError):  # noqa: PT027
            php_library.manifest({"require": {"php": ">=8.3"}, "autoload": {}}, "1.2.3")

    def test_each_release_gets_a_commit_and_a_tag(self) -> None:
        """Two releases give two commits and two tags."""
        remote = self.remote()

        assert php_library.push(ROOT, "1.2.3", str(remote)) == "published v1.2.3"
        assert php_library.push(ROOT, "1.2.4", str(remote)) == "published v1.2.4"

        assert php_library.git(remote, "tag", "--list") == "v1.2.3\nv1.2.4"
        assert php_library.git(remote, "rev-list", "--count", "main") == "2"
        assert '"ext-spikard_php": "1.2.3"' in php_library.git(remote, "show", "v1.2.3:composer.json")

    def test_a_second_run_changes_nothing(self) -> None:
        """A release job can run again."""
        remote = self.remote()
        php_library.push(ROOT, "1.2.3", str(remote))
        commit = php_library.git(remote, "rev-parse", "v1.2.3")

        assert php_library.push(ROOT, "1.2.3", str(remote)) == "v1.2.3 is already published"
        assert php_library.git(remote, "rev-parse", "main") == commit

    def test_a_tag_with_other_files_is_not_moved(self) -> None:
        """A published tag keeps its files."""
        remote = self.remote()
        php_library.push(ROOT, "1.2.3", str(remote))
        commit = php_library.git(remote, "rev-parse", "v1.2.3")
        changed = self.directory / "checkout"
        shutil.copytree(ROOT / php_library.SOURCE / "src", changed / php_library.SOURCE / "src")
        for name in ("composer.json", "LICENSE"):
            shutil.copyfile(ROOT / php_library.SOURCE / name, changed / php_library.SOURCE / name)
        (changed / php_library.SOURCE / "src/Added.php").write_text("<?php\n", encoding="utf-8")

        with self.assertRaises(php_library.LibraryError):  # noqa: PT027
            php_library.push(changed, "1.2.3", str(remote))
        assert php_library.git(remote, "rev-parse", "v1.2.3") == commit


if __name__ == "__main__":
    unittest.main()
