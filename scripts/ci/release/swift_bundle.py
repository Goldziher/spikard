"""Pin the checksum of the Swift bundle in Package.swift, and check the bundle a release publishes.

usage: swift_bundle.py pin --version 1.2.3 --checksum SHA256 [repository-root]
       swift_bundle.py status --version 1.2.3 [--require-pin | --rehearsal] [repository-root]
       swift_bundle.py record --version 1.2.3 --bundle DIR [repository-root]
       swift_bundle.py verify --version 1.2.3 --bundle DIR [repository-root]

SwiftPM reads the checksum from the tagged Package.swift, so it is written before the tag exists (`pin`) and the tag is
never moved. `status` writes `pinned` and `checksum` to GITHUB_OUTPUT. With `--rehearsal` it reports `pinned=false` once
the tag of the version exists: that bundle belongs to the release, and the sources have moved on. `record` writes the git object ids of the
sources next to the bundle that was built from them. `verify` checks that DIR holds the pinned bundle and that the
current commit has the same sources. It compares contents, not commits: after a squash merge the commit the bundle was
built from is on no branch.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

import platforms
from release_manifest import SWIFT_BUNDLE, digest
from verify_registries import write_output

MANIFEST = "Package.swift"
RECORD = SWIFT_BUNDLE.replace(".zip", ".sources.json")
PLACEHOLDER = "__ALEF_SWIFT_CHECKSUM__"
SHA256 = re.compile(r"[0-9a-f]{64}")
BINARY_TARGET = re.compile(
    rf'(?P<url>/releases/download/v(?P<version>[^/"]+)/{re.escape(SWIFT_BUNDLE)}",\s*checksum: ")(?P<checksum>[^"]*)"'
)
# What the bundle is built from. Anything else may change between building it and tagging. ~keep
SOURCES = (".cargo", "Cargo.lock", "Cargo.toml", "crates", "packages/swift", "rust-toolchain.toml")


class SwiftError(RuntimeError):
    """The manifest or the bundle does not belong to this release."""


def read_pin(root: Path, version: str) -> str:
    """The checksum in Package.swift, which must name the bundle of this version."""
    found = BINARY_TARGET.findall((root / MANIFEST).read_text(encoding="utf-8"))
    if len(found) != 1:
        raise SwiftError(f"{MANIFEST} must name {SWIFT_BUNDLE} with a checksum exactly once, found {len(found)}")
    _, manifest_version, checksum = found[0]
    if manifest_version != version:
        raise SwiftError(f"{MANIFEST} downloads the bundle of {manifest_version}, not of {version}")
    if checksum != PLACEHOLDER and not SHA256.fullmatch(checksum):
        raise SwiftError(f"{MANIFEST} has a checksum that is not a SHA-256: {checksum!r}")
    return checksum


def pin(root: Path, version: str, checksum: str) -> None:
    """Write the checksum into Package.swift."""
    if not SHA256.fullmatch(checksum):
        raise SwiftError(f"not a SHA-256: {checksum!r}")
    read_pin(root, version)
    path = root / MANIFEST
    text = path.read_text(encoding="utf-8")
    path.write_text(BINARY_TARGET.sub(lambda match: f'{match["url"]}{checksum}"', text), encoding="utf-8")
    print(f"pinned {checksum} in {path}")


def is_tagged(root: Path, version: str) -> bool:
    """Whether the remote has the tag of the version. A checkout of CI does not hold the tags."""
    reference = f"refs/tags/v{version}"
    command = ["git", "-C", str(root), "ls-remote", "origin", reference]
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode:
        raise SwiftError(f"cannot read the tags of the remote: {result.stderr.strip()}")
    return any(line.split("\t")[1] == reference for line in result.stdout.splitlines())


def status(root: Path, version: str, *, require: bool = False, rehearsal: bool = False) -> None:
    """Report whether the bundle with the pinned checksum is the one to publish."""
    checksum = read_pin(root, version)
    pinned = checksum != PLACEHOLDER
    if require and not pinned:
        raise SwiftError(f"{MANIFEST} has no checksum; run publish-prepare.yaml and pin its checksum before tagging")
    print(f"{MANIFEST} for {version}: {checksum}")
    # Before the tag exists, a stale pin must fail the rehearsal, because the release would refuse it too. ~keep
    if rehearsal and pinned and is_tagged(root, version):
        print(f"v{version} is already tagged, so this rehearsal builds its own bundle")
        pinned = False
    write_output("pinned", str(pinned).lower())
    write_output("checksum", checksum if pinned else "")


def source_objects(root: Path) -> dict[str, str]:
    """The git object id of each source in the current commit. Equal ids mean equal contents."""
    command = ["git", "-C", str(root), "ls-tree", "--full-tree", "HEAD", "--", *SOURCES]
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode:
        raise SwiftError(f"cannot read the sources of the current commit: {result.stderr.strip()}")
    found = {}
    for line in result.stdout.splitlines():
        details, name = line.split("\t")
        found[name] = details.split()[2]
    if missing := sorted(set(SOURCES) - found.keys()):
        raise SwiftError(f"the current commit has no {', '.join(missing)}")
    return found


def record(root: Path, version: str, directory: Path) -> None:
    """Write down which sources the bundle was built from."""
    read_pin(root, version)
    if not (directory / SWIFT_BUNDLE).is_file():
        raise SwiftError(f"{directory} holds no {SWIFT_BUNDLE}")
    objects = source_objects(root)
    (directory / RECORD).write_text(json.dumps(objects, indent=2) + "\n", encoding="utf-8")
    print(f"recorded {len(objects)} sources in {directory / RECORD}")


def verify(root: Path, version: str, directory: Path) -> None:
    """Check the bundle against the manifest, and the sources it was built from against the current ones."""
    checksum, bundle = read_pin(root, version), directory / SWIFT_BUNDLE
    found = digest(bundle)
    if found != checksum:
        raise SwiftError(f"{bundle.name} has the checksum {found}, but {MANIFEST} pins {checksum}")
    built = json.loads((directory / RECORD).read_text(encoding="utf-8"))
    current = source_objects(root)
    if changed := sorted(name for name in current if built.get(name) != current[name]):
        raise SwiftError(f"changed since the bundle was built: {', '.join(changed)}; build the bundle again")
    print(f"{bundle.name} matches {MANIFEST} and {len(current)} sources of the current commit")


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description="Pin and verify the Swift bundle.")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("pin", "status", "record", "verify"):
        command = commands.add_parser(name)
        command.add_argument("root", nargs="?", type=Path, default=platforms.ROOT)
        command.add_argument("--version", required=True)
    commands.choices["pin"].add_argument("--checksum", required=True)
    modes = commands.choices["status"].add_mutually_exclusive_group()
    modes.add_argument("--require-pin", action="store_true")
    modes.add_argument("--rehearsal", action="store_true")
    for name in ("record", "verify"):
        commands.choices[name].add_argument("--bundle", required=True, type=Path)
    arguments = parser.parse_args(argv)
    try:
        if arguments.command == "pin":
            pin(arguments.root, arguments.version, arguments.checksum)
        elif arguments.command == "status":
            status(arguments.root, arguments.version, require=arguments.require_pin, rehearsal=arguments.rehearsal)
        elif arguments.command == "record":
            record(arguments.root, arguments.version, arguments.bundle)
        else:
            verify(arguments.root, arguments.version, arguments.bundle)
    except (OSError, SwiftError, ValueError, KeyError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
