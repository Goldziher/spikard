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
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)

    def remote(self) -> Path:
        remote = self.directory / "remote.git"
        php_library.git(self.directory, "init", "--quiet", "--bare", str(remote))
        return remote

    def test_the_package_holds_the_sources_and_requires_the_same_extension(self) -> None:
        package = self.directory / "package"
        php_library.build(ROOT, "1.2.3-rc.1", package)

        files = sorted(path.relative_to(package).as_posix() for path in package.rglob("*") if path.is_file())
        self.assertEqual(["LICENSE", "README.md", "composer.json", "src/App.php"], files)
        manifest = json.loads((package / "composer.json").read_text(encoding="utf-8"))
        self.assertEqual("goldziher/spikard-app", manifest["name"])
        self.assertEqual("library", manifest["type"])
        self.assertEqual("1.2.3-rc.1", manifest["require"]["ext-spikard_php"])
        self.assertEqual({"psr-4": {"Spikard\\": "src/"}}, manifest["autoload"])
        self.assertNotIn("config", manifest)
        self.assertIn("class `Spikard\\App`", (package / "README.md").read_text(encoding="utf-8"))

    def test_a_directory_with_files_is_refused(self) -> None:
        (self.directory / "kept").write_text("", encoding="utf-8")
        with self.assertRaises(php_library.LibraryError):
            php_library.build(ROOT, "1.2.3", self.directory)

    def test_a_manifest_without_the_extension_is_refused(self) -> None:
        with self.assertRaises(php_library.LibraryError):
            php_library.manifest({"require": {"php": ">=8.3"}, "autoload": {}}, "1.2.3")

    def test_each_release_gets_a_commit_and_a_tag(self) -> None:
        remote = self.remote()

        self.assertEqual("published v1.2.3", php_library.push(ROOT, "1.2.3", str(remote)))
        self.assertEqual("published v1.2.4", php_library.push(ROOT, "1.2.4", str(remote)))

        self.assertEqual("v1.2.3\nv1.2.4", php_library.git(remote, "tag", "--list"))
        self.assertEqual("2", php_library.git(remote, "rev-list", "--count", "main"))
        self.assertIn('"ext-spikard_php": "1.2.3"', php_library.git(remote, "show", "v1.2.3:composer.json"))

    def test_a_second_run_changes_nothing(self) -> None:
        remote = self.remote()
        php_library.push(ROOT, "1.2.3", str(remote))
        commit = php_library.git(remote, "rev-parse", "v1.2.3")

        self.assertEqual("v1.2.3 is already published", php_library.push(ROOT, "1.2.3", str(remote)))
        self.assertEqual(commit, php_library.git(remote, "rev-parse", "main"))

    def test_a_tag_with_other_files_is_not_moved(self) -> None:
        remote = self.remote()
        php_library.push(ROOT, "1.2.3", str(remote))
        commit = php_library.git(remote, "rev-parse", "v1.2.3")
        changed = self.directory / "checkout"
        shutil.copytree(ROOT / php_library.SOURCE / "src", changed / php_library.SOURCE / "src")
        for name in ("composer.json", "LICENSE"):
            shutil.copyfile(ROOT / php_library.SOURCE / name, changed / php_library.SOURCE / name)
        (changed / php_library.SOURCE / "src/Added.php").write_text("<?php\n", encoding="utf-8")

        with self.assertRaises(php_library.LibraryError):
            php_library.push(changed, "1.2.3", str(remote))
        self.assertEqual(commit, php_library.git(remote, "rev-parse", "v1.2.3"))


if __name__ == "__main__":
    unittest.main()
