"""Build the npm packages of the CLI from the archives of a release.

usage: build_npm_packages.py --version 1.2.3 --archives DIR --out DIR

Writes one directory per package: `<out>/platform/<name>` for the binary of each target and `<out>/main` for
`@spikard/cli`, which depends on all of them. npm has to serve the platform packages before the main package, so the two
are apart. The build fails when an archive is missing, because `npm install` would skip that platform without a word.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
import tarfile
import zipfile
from pathlib import Path
from typing import NamedTuple

SOURCE = Path(__file__).resolve().parent.parent / "npm"
MAIN_PACKAGE = "@spikard/cli"
MAIN_FILES = ("README.md", "lib")
VERSION = re.compile(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?")
EXECUTABLE = 0o755


class Platform(NamedTuple):
    """One target of the release and how npm calls it."""

    target: str
    suffix: str
    os: str
    cpu: str
    libc: str | None = None


PLATFORMS = (
    Platform("x86_64-unknown-linux-gnu", "linux-x64-gnu", "linux", "x64", "glibc"),
    Platform("aarch64-unknown-linux-gnu", "linux-arm64-gnu", "linux", "arm64", "glibc"),
    Platform("aarch64-apple-darwin", "darwin-arm64", "darwin", "arm64"),
    Platform("x86_64-pc-windows-msvc", "win32-x64-msvc", "win32", "x64"),
)


class PackageError(RuntimeError):
    """The packages cannot be built from what was given."""


def read_binary(archives: Path, version: str, platform: Platform) -> tuple[str, bytes]:
    """The file name and the content of the binary, which is at the root of the archive."""
    windows = platform.os == "win32"
    name = "spikard.exe" if windows else "spikard"
    archive = archives / f"spikard-cli-{version}-{platform.target}.{'zip' if windows else 'tar.gz'}"
    if not archive.is_file():
        raise PackageError(f"{archive} does not exist")
    try:
        if windows:
            with zipfile.ZipFile(archive) as bundle:
                content = bundle.read(name)
        else:
            with tarfile.open(archive) as bundle:
                member = bundle.extractfile(name)
                content = member.read() if member else b""
    except KeyError as error:
        raise PackageError(f"{archive} holds no {name}") from error
    if not content:
        raise PackageError(f"{archive}: {name} is empty")
    return name, content


def write_manifest(directory: Path, manifest: dict[str, object]) -> None:
    """Write package.json."""
    (directory / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


def platform_manifest(main: dict[str, object], version: str, platform: Platform) -> dict[str, object]:
    """The manifest of a platform package. npm installs it only where os, cpu and libc match."""
    manifest: dict[str, object] = {
        "name": f"{MAIN_PACKAGE}-{platform.suffix}",
        "version": version,
        "description": f"The spikard binary for {platform.target}",
        **{key: main[key] for key in ("homepage", "license", "repository")},
        "files": ["bin"],
        "os": [platform.os],
        "cpu": [platform.cpu],
    }
    if platform.libc:
        manifest["libc"] = [platform.libc]
    return manifest


def build(version: str, archives: Path, out: Path) -> list[Path]:
    """Write every package and return the directories, the main package last."""
    if not VERSION.fullmatch(version):
        raise PackageError(f"not a version: {version}")
    main = json.loads((SOURCE / "package.json").read_text(encoding="utf-8"))
    names = [f"{MAIN_PACKAGE}-{platform.suffix}" for platform in PLATFORMS]
    if sorted(names) != sorted(main["optionalDependencies"]):
        raise PackageError(f"optionalDependencies of {SOURCE / 'package.json'} are not the packages: {names}")
    binaries = [read_binary(archives, version, platform) for platform in PLATFORMS]

    directories = []
    for platform, (name, content) in zip(PLATFORMS, binaries, strict=True):
        directory = out / "platform" / platform.suffix
        binary = directory / "bin" / name
        binary.parent.mkdir(parents=True)
        binary.write_bytes(content)
        binary.chmod(EXECUTABLE)
        write_manifest(directory, platform_manifest(main, version, platform))
        directories.append(directory)

    directory = out / "main"
    directory.mkdir()
    for entry in MAIN_FILES:
        source = SOURCE / entry
        (shutil.copytree if source.is_dir() else shutil.copy2)(source, directory / entry)
    write_manifest(
        directory, {**main, "version": version, "optionalDependencies": dict.fromkeys(sorted(names), version)}
    )
    return [*directories, directory]


def main(argv: list[str]) -> int:
    """Build the packages and print their directories."""
    parser = argparse.ArgumentParser(description="Build the npm packages of the CLI from the archives of a release.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--archives", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    arguments = parser.parse_args(argv)
    try:
        directories = build(arguments.version, arguments.archives, arguments.out)
    except (PackageError, OSError) as error:
        sys.stderr.write(f"build_npm_packages: {error}\n")
        return 1
    for directory in directories:
        sys.stdout.write(f"{directory}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
