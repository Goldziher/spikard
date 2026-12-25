"""Hash the Zig release tarball, write its URL and hash into its README, and build a project that depends on it.

usage: zig_package.py finish --version 1.2.3 TARBALL
       zig_package.py consume TARBALL-OR-URL
       zig_package.py placeholders [--root repository-root]

`finish` asks `zig fetch` for the package hash, replaces the installation section of the README in the tarball, and
checks that the hash is still the same: README.md is not in `.paths` of build.zig.zon, so it does not count.

`consume` does what a user does, in a new directory with an empty cache: `zig fetch --save=spikard`, then `zig build` of
a program that calls the library. It checks what the package holds, because nothing of this repository is there.

`placeholders` fails when alef.toml names a placeholder, or any tracked file has one as a hash or checksum.
"""

from __future__ import annotations

import argparse
import gzip
import io
import os
import re
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

import platforms

PACKAGE = "spikard"
README = "README.md"
CONFIG = "alef.toml"
PLACEHOLDER = "PLACEHOLDER"
HASH = re.compile(rf"{PACKAGE}-(?P<version>\d+\.\d+\.\d+(?:-[0-9a-z.]+)?)-[0-9A-Za-z_-]{{40,}}")
HASH_FIELD = re.compile(rf"(?:hash|checksum|sha256)\W+[\"'][^\"'\n]*{PLACEHOLDER}", re.IGNORECASE)
INSTALLATION = re.compile(r"(?ms)^## Installation\n.*?(?=^##)")
RELEASE_URL = "https://github.com/Goldziher/spikard/releases/download/v{version}/spikard-zig-v{version}.tar.gz"
SECTION = """## Installation

```bash
zig fetch --save={package} {url}
```

This adds the package to `build.zig.zon`:

```zig
.dependencies = .{{
    .{package} = .{{
        .url = "{url}",
        .hash = "{digest}",
    }},
}},
```

"""
BUILD = """const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const package = b.dependency("spikard", .{ .target = target, .optimize = optimize });
    const module = b.createModule(.{
        .root_source_file = b.path("src/main.zig"),
        .target = target,
        .optimize = optimize,
    });
    module.addImport("spikard", package.module("spikard"));
    b.installArtifact(b.addExecutable(.{ .name = "consumer", .root_module = module }));
}
"""
# A call, not only an import: Zig does not analyze or link a declaration that nothing uses. ~keep
PROGRAM = """const spikard = @import("spikard");

pub fn main() void {
    _ = spikard._last_error();
}
"""


class ZigError(RuntimeError):
    """The package cannot be used."""


def zig(directory: Path, *arguments: str) -> str:
    """Run zig with a cache of its own and return what it prints."""
    environment = {**os.environ, "ZIG_GLOBAL_CACHE_DIR": str(directory / "global-cache")}
    command = ["zig", *arguments]
    try:
        result = subprocess.run(command, cwd=directory, env=environment, stdout=subprocess.PIPE, text=True, check=False)
    except FileNotFoundError as error:
        raise ZigError("zig is not installed") from error
    if result.returncode:
        raise ZigError(f"zig {arguments[0]} failed with exit code {result.returncode}")
    return result.stdout.strip()


def new_project(directory: Path) -> None:
    """Create a project that calls the package. `zig init` chooses the fingerprint."""
    zig(directory, "init")
    (directory / "build.zig").write_text(BUILD, encoding="utf-8")
    (directory / "src/main.zig").write_text(PROGRAM, encoding="utf-8")


def package_hash(project: Path, source: str) -> str:
    """The hash that belongs into build.zig.zon."""
    digest = zig(project, "fetch", source)
    if not HASH.fullmatch(digest):
        raise ZigError(f"zig fetch printed no package hash: {digest!r}")
    return digest


def rewrite_readme(tarball: Path, section: str) -> None:
    """Replace the installation section of the README in the tarball."""
    buffer = io.BytesIO()
    replaced = 0
    with (
        tarfile.open(tarball, "r:gz") as source,
        gzip.GzipFile(fileobj=buffer, mode="wb", mtime=0) as compressed,
        tarfile.open(fileobj=compressed, mode="w") as target,
    ):
        for member in source.getmembers():
            content = source.extractfile(member)
            if content and member.name.removeprefix("./") == README:
                text, count = INSTALLATION.subn(lambda _: section, content.read().decode("utf-8"))
                replaced += count
                data = text.encode("utf-8")
                member.size, content = len(data), io.BytesIO(data)
            target.addfile(member, content)
    if replaced != 1:
        raise ZigError(f"{README} in {tarball.name} must have one installation section, found {replaced}")
    tarball.write_bytes(buffer.getvalue())


def finish(tarball: Path, version: str) -> str:
    """Write the URL and the hash into the tarball and return the hash."""
    if not platforms.VERSION.fullmatch(version):
        raise ZigError(f"the version must look like 1.2.3 or 1.2.3-rc.4, not {version}")
    source = str(tarball.resolve())
    url = RELEASE_URL.format(version=version)
    if not url.endswith(f"/{tarball.name}"):
        raise ZigError(f"the release URL {url} does not name {tarball.name}")
    with tempfile.TemporaryDirectory() as directory:
        # `zig fetch` looks for a build.zig in the current directory. ~keep
        project = Path(directory)
        new_project(project)
        digest = package_hash(project, source)
        rewrite_readme(tarball, SECTION.format(package=PACKAGE, url=url, digest=digest))
        if (after := package_hash(project, source)) != digest:
            raise ZigError(f"the README changed the package hash from {digest} to {after}")
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a", encoding="utf-8") as file:
            file.write(f"Zig package: {url}\n\nHash: `{digest}`\n")
    return f"{url}\n{digest}"


def consume(source: str) -> str:
    """Add the package to a new project and build it."""
    location = source if source.startswith(("http://", "https://")) else str(Path(source).resolve())
    with tempfile.TemporaryDirectory() as directory:
        project = Path(directory)
        new_project(project)
        zig(project, "fetch", f"--save={PACKAGE}", location)
        manifest = (project / "build.zig.zon").read_text(encoding="utf-8")
        found = HASH.search(manifest)
        if not found:
            raise ZigError("zig fetch --save wrote no package hash into build.zig.zon")
        zig(project, "build")
        if not any((project / "zig-out/bin").glob("consumer*")):
            raise ZigError("zig build made no program")
    return f"built a project that depends on {found[0]}"


def check_placeholders(root: Path) -> str:
    """Search every tracked file."""
    command = ["git", "-C", str(root), "ls-files", "-z"]
    listed = subprocess.run(command, capture_output=True, text=True, check=True)
    names = [name for name in listed.stdout.split("\0") if name]
    examined, found = 0, []
    for name in names:
        path = root / name
        if not path.is_file():
            continue
        examined += 1
        content = path.read_bytes()
        if PLACEHOLDER.encode() not in content:
            continue
        text = content.decode("utf-8", errors="replace")
        for number, line in enumerate(text.splitlines(), 1):
            if HASH_FIELD.search(line) or (name == CONFIG and PLACEHOLDER in line):
                found.append(f"{name}:{number}")
    if CONFIG not in names:
        raise ZigError(f"{CONFIG} is not among the {examined} files examined in {root}")
    if found:
        raise ZigError(f"a placeholder instead of a hash: {', '.join(found)}")
    return f"examined {examined} files, found no placeholder hash"


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description="Finish and check the Zig release tarball.")
    commands = parser.add_subparsers(dest="command", required=True)
    finishing = commands.add_parser("finish")
    finishing.add_argument("--version", required=True)
    finishing.add_argument("tarball", type=Path)
    commands.add_parser("consume").add_argument("source")
    commands.add_parser("placeholders").add_argument("--root", type=Path, default=platforms.ROOT)
    arguments = parser.parse_args(argv)
    try:
        if arguments.command == "finish":
            message = finish(arguments.tarball, arguments.version)
        elif arguments.command == "consume":
            message = consume(arguments.source)
        else:
            message = check_placeholders(arguments.root)
    except (ZigError, OSError, tarfile.TarError, subprocess.CalledProcessError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(message)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
