"""Build the npm packages of the CLI from small archives."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

VERSION = "1.2.3-rc.4"
SCRIPT = Path(__file__).resolve().parents[1] / "build_npm_packages.py"


def load_script() -> object:
    """Import the script by its path."""
    spec = importlib.util.spec_from_file_location("build_npm_packages", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


script = load_script()


class BuildNpmPackagesTests(unittest.TestCase):
    """Every case starts from a complete set of archives."""

    def setUp(self) -> None:
        """Pack the target name in place of each binary."""
        directory = tempfile.TemporaryDirectory(prefix="spikard-npm-packages-")
        self.addCleanup(directory.cleanup)
        self.archives = Path(directory.name) / "archives"
        self.out = Path(directory.name) / "out"
        self.archives.mkdir()
        for platform in script.PLATFORMS:
            self.pack(platform, platform.target.encode())

    def archive(self, platform: object) -> Path:
        """The path of the archive of a target."""
        extension = "zip" if platform.os == "win32" else "tar.gz"
        return self.archives / f"spikard-cli-{VERSION}-{platform.target}.{extension}"

    def pack(self, platform: object, content: bytes) -> None:
        """Write an archive with the binary at its root, like build-cli in publish.yaml."""
        if platform.os == "win32":
            with zipfile.ZipFile(self.archive(platform), "w") as bundle:
                bundle.writestr("spikard.exe", content)
            return
        with tarfile.open(self.archive(platform), "w:gz") as bundle:
            member = tarfile.TarInfo("spikard")
            member.size = len(content)
            bundle.addfile(member, io.BytesIO(content))

    def test_every_platform_package_holds_the_binary_of_its_target(self) -> None:
        """A swapped binary would install and then fail to start."""
        script.build(VERSION, self.archives, self.out)
        for platform in script.PLATFORMS:
            directory = self.out / "platform" / platform.suffix
            binary = directory / "bin" / ("spikard.exe" if platform.os == "win32" else "spikard")
            manifest = json.loads((directory / "package.json").read_text())
            assert binary.read_bytes() == platform.target.encode()
            assert binary.stat().st_mode & 0o111
            assert manifest["name"] == f"@spikard/cli-{platform.suffix}"
            assert (manifest["version"], manifest["os"], manifest["cpu"]) == (VERSION, [platform.os], [platform.cpu])
            assert manifest.get("libc") == (["glibc"] if platform.os == "linux" else None)

    def test_the_main_package_pins_every_platform_package(self) -> None:
        """A range could combine the launcher with the binary of another release."""
        directories = script.build(VERSION, self.archives, self.out)
        assert directories[-1] == self.out / "main"
        manifest = json.loads((self.out / "main/package.json").read_text())
        assert manifest["version"] == VERSION
        assert manifest["optionalDependencies"] == {
            f"@spikard/cli-{platform.suffix}": VERSION for platform in script.PLATFORMS
        }
        for entry in ["README.md", "lib/spikard.js", "lib/platform.js"]:
            assert (self.out / "main" / entry).is_file(), entry
        assert not (self.out / "main/test").exists()

    def test_a_missing_or_empty_binary_stops_the_build(self) -> None:
        """Nothing is written, so an incomplete set cannot be published."""
        platform = script.PLATFORMS[0]
        self.pack(platform, b"")
        self.assert_refused("is empty")
        self.archive(platform).unlink()
        self.assert_refused("does not exist")

    def test_a_version_that_is_no_version_is_refused(self) -> None:
        """The version is part of file names."""
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            assert script.main(["--version", "../1.2.3", "--archives", str(self.archives), "--out", str(self.out)]) == 1
        assert "not a version" in stderr.getvalue()

    def assert_refused(self, message: str) -> None:
        """Run the command line and require an error and no output."""
        arguments = ["--version", VERSION, "--archives", str(self.archives), "--out", str(self.out)]
        with contextlib.redirect_stderr(io.StringIO()) as stderr:
            assert script.main(arguments) == 1
        assert message in stderr.getvalue()
        assert not self.out.exists()


if __name__ == "__main__":
    unittest.main()
