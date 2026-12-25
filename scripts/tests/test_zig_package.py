"""Tests for the Zig release tarball. A stand-in for the `zig` command answers, so no toolchain is needed."""

from __future__ import annotations

import io
import os
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))

import zig_package  # noqa: E402

VERSION = "1.0.0"
DIGEST = "spikard-1.0.0-rc.100-344cU40YAAB7b3_iapRUOYG1fK_WOwFLRQbBMMIu2ott"
DEPENDENCY = """.{
    .dependencies = .{
        .spikard = .{
            .url = "https://example.com/spikard.tar.gz",
            .hash = "stale",
        },
    },
}
"""


class ZigPackageTests(unittest.TestCase):
    """The README names the real URL and hash, and a missing hash fails."""

    def setUp(self) -> None:
        """A tarball with the committed README."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.tarball = self.root / f"spikard-zig-v{VERSION}.tar.gz"
        self.pack({"./README.md": (ROOT / "packages/zig/README.md").read_text(encoding="utf-8"), "./build.zig": "x"})

    def pack(self, files: dict[str, str]) -> None:
        """Write the tarball."""
        with tarfile.open(self.tarball, "w:gz") as archive:
            for name, text in files.items():
                member = tarfile.TarInfo(name)
                member.size = len(text.encode())
                archive.addfile(member, io.BytesIO(text.encode()))

    def run_script(self, *arguments: str, digests: tuple[str, ...] = (DIGEST, DIGEST)) -> tuple[int, str]:
        """Run the script; `zig fetch` prints the digests in turn."""
        answers = list(digests)

        def zig(directory: Path, *command: str) -> str:
            manifest = directory / "build.zig.zon"
            if command[0] == "init":
                (directory / "src").mkdir()
                manifest.write_text(".{}", encoding="utf-8")
            elif command[0] == "build":
                (directory / "zig-out/bin").mkdir(parents=True)
                (directory / "zig-out/bin/consumer").touch()
            elif command[1].startswith("--save"):
                manifest.write_text(f'.hash = "{answers.pop(0)}"', encoding="utf-8")
            else:
                return answers.pop(0)
            return ""

        output = io.StringIO()
        environment = {"GITHUB_STEP_SUMMARY": str(self.root / "summary")}
        with (
            mock.patch.object(zig_package, "zig", side_effect=zig),
            mock.patch.dict(os.environ, environment),
            redirect_stdout(output),
            redirect_stderr(output),
        ):
            code = zig_package.main(list(arguments))
        return code, output.getvalue()

    def finish(self, *digests: str) -> tuple[int, str]:
        """Finish the tarball."""
        return self.run_script("finish", f"--version={VERSION}", str(self.tarball), digests=digests)

    def test_the_readme_has_the_url_and_the_hash(self) -> None:
        """Only the installation section changes, and every other file stays."""
        code, output = self.finish(DIGEST, DIGEST)
        assert code == 0, output
        with tarfile.open(self.tarball) as archive:
            assert archive.getnames() == ["./README.md", "./build.zig"]
            readme = archive.extractfile("./README.md").read().decode()
        url = zig_package.RELEASE_URL.format(version=VERSION)
        assert f"zig fetch --save=spikard {url}\n" in readme
        assert f'.hash = "{DIGEST}"' in readme
        assert "<tarball-url>" not in readme
        assert "### System Requirements" in readme
        assert DIGEST in (self.root / "summary").read_text(encoding="utf-8")

    def test_an_empty_or_changed_hash_fails(self) -> None:
        """The release job stops when the hash step gives nothing."""
        before = self.tarball.read_bytes()
        for digest in ("", "spikard-1.0.0-", "error: no hash"):
            code, output = self.finish(digest)
            assert code == 1
            assert "printed no package hash" in output
            assert self.tarball.read_bytes() == before
        code, output = self.finish(DIGEST, f"{DIGEST}x")
        assert code == 1
        assert "the README changed the package hash" in output

    def test_a_readme_without_the_section_fails(self) -> None:
        """A package without instructions is not released."""
        for files in ({"./README.md": "# Spikard\n"}, {"./build.zig": "x"}):
            self.pack(files)
            code, output = self.finish(DIGEST, DIGEST)
            assert code == 1
            assert "must have one installation section, found 0" in output

    def test_a_tarball_with_another_name_fails(self) -> None:
        """The URL must be the one the release serves."""
        code, output = self.run_script("finish", "--version=1.0.1", str(self.tarball))
        assert code == 1
        assert "does not name" in output

    def test_a_project_can_depend_on_the_package(self) -> None:
        """`zig fetch --save` must write a hash."""
        assert self.run_script("consume", str(self.tarball))[0] == 0
        code, output = self.run_script("consume", str(self.tarball), digests=("",))
        assert code == 1
        assert "wrote no package hash" in output

    def test_a_placeholder_hash_fails(self) -> None:
        """In alef.toml, and as a hash anywhere else."""

        def check(files: dict[str, str]) -> tuple[int, str]:
            with tempfile.TemporaryDirectory() as directory:
                for name, text in files.items():
                    (Path(directory) / name).write_text(text, encoding="utf-8")
                for command in (["git", "init", "--quiet", directory], ["git", "-C", directory, "add", "--all"]):
                    subprocess.run(command, check=True)
                return self.run_script("placeholders", f"--root={directory}")

        code, output = check({"alef.toml": "", "page.js": "{ SHOW_PLACEHOLDER: 100 }"})
        assert (code, "examined 2 files" in output) == (0, True), output
        assert "alef.toml:1" in check({"alef.toml": "x = 'PLACEHOLDER'"})[1]
        stale = zig_package.PLACEHOLDER
        assert check({"alef.toml": "", "a.zon": f'.hash = "a-{stale}1",'})[0] == 1
        code, output = check({"other": ""})
        assert code == 1
        assert "alef.toml is not among the 1 files" in output

    def inject(self, zon: str, digest: str) -> tuple[int, str, str]:
        """Run zig-inject-dep-hashes.py with a `zig` that prints the digest."""
        (self.root / "build.zig.zon").write_text(zon, encoding="utf-8")
        command = self.root / "zig"
        command.write_text(f"#!/bin/sh\necho '{digest}'\n", encoding="utf-8")
        command.chmod(0o755)
        environment = {**os.environ, "PATH": f"{self.root}{os.pathsep}{os.environ['PATH']}"}
        script = [sys.executable, str(ROOT / "scripts/ci/zig-inject-dep-hashes.py")]
        result = subprocess.run(script, cwd=self.root, env=environment, capture_output=True, text=True, check=False)
        return result.returncode, result.stderr, (self.root / "build.zig.zon").read_text(encoding="utf-8")

    def test_the_test_app_gets_a_real_hash_or_fails(self) -> None:
        """An empty hash or no dependency is not a pass, and leaves the file alone."""
        code, _, zon = self.inject(DEPENDENCY, DIGEST)
        assert code == 0
        assert f'.hash = "{DIGEST}"' in zon
        assert "stale" not in zon
        code, errors, zon = self.inject(DEPENDENCY, "")
        assert (code, zon) == (1, DEPENDENCY)
        assert "printed no hash" in errors
        code, errors, _ = self.inject(".{ .dependencies = .{} }", DIGEST)
        assert code == 1
        assert "names no dependency" in errors

    def test_the_test_app_runs_every_suite_under_the_launcher(self) -> None:
        """A build file that alef may not write goes stale, and a suite it does not name never runs."""
        app = ROOT / "test_apps/zig"
        build = (app / "build.zig").read_text(encoding="utf-8")
        suites = sorted(path.name for path in (app / "src").glob("*_test.zig"))
        assert suites
        assert [name for name in suites if f'b.path("src/{name}")' not in build] == []
        assert build.count("b.addRunArtifact(mock_server_launcher)") == len(suites)
        assert "pathFromRoot" not in build
        config = tomllib.loads((ROOT / "alef.toml").read_text(encoding="utf-8"))
        assert "test_apps/zig/build.zig" not in config["workspace"]["ownership"]["user_owned"]


if __name__ == "__main__":
    unittest.main()
