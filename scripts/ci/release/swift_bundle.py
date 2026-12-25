"""Pin the checksum of the Swift bundle in Package.swift, and check the bundle a release publishes.

usage: swift_bundle.py pin --version 1.2.3 --checksum SHA256 [repository-root]
       swift_bundle.py status --version 1.2.3 [--require-pin] [repository-root]
       swift_bundle.py verify --version 1.2.3 --bundle DIR [repository-root]

SwiftPM reads the checksum from the tagged Package.swift, so it is written before the tag exists (`pin`) and the tag is
never moved. `status` writes `pinned` and `checksum` to GITHUB_OUTPUT. `verify` checks that DIR holds the pinned bundle
and that it was built from the Rust and Swift sources of the current commit.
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
RECEIPT = SWIFT_BUNDLE.replace(".zip", ".release.json")
PLACEHOLDER = "__ALEF_SWIFT_CHECKSUM__"
SHA256 = re.compile(r"[0-9a-f]{64}")
COMMIT = re.compile(r"[0-9a-f]{40}")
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


def status(root: Path, version: str, *, require: bool) -> None:
    """Report whether a checksum is pinned."""
    checksum = read_pin(root, version)
    pinned = checksum != PLACEHOLDER
    if require and not pinned:
        raise SwiftError(f"{MANIFEST} has no checksum; run publish-prepare.yaml and pin its checksum before tagging")
    print(f"{MANIFEST} for {version}: {checksum}")
    write_output("pinned", str(pinned).lower())
    write_output("checksum", checksum if pinned else "")


def changed_sources(root: Path, source: str) -> list[str]:
    """The bundle's inputs that differ between the commit it was built from and the current one."""
    command = ["git", "-C", str(root), "diff", "--name-only", source, "HEAD", "--", *SOURCES]
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode:
        raise SwiftError(f"cannot compare with the source commit {source}: {result.stderr.strip()}")
    return result.stdout.splitlines()


def verify(root: Path, version: str, directory: Path) -> None:
    """Check the bundle against the manifest and its receipt against the current sources."""
    checksum, bundle = read_pin(root, version), directory / SWIFT_BUNDLE
    found = digest(bundle)
    if found != checksum:
        raise SwiftError(f"{bundle.name} has the checksum {found}, but {MANIFEST} pins {checksum}")
    source = json.loads((directory / RECEIPT).read_text(encoding="utf-8"))["source"]
    if not COMMIT.fullmatch(source):
        raise SwiftError(f"{RECEIPT} names no source commit")
    if changed := changed_sources(root, source):
        raise SwiftError(
            f"{len(changed)} source files changed since the bundle was built from {source}, first {changed[0]}; "
            "build the bundle again"
        )
    print(f"{bundle.name} matches {MANIFEST} and the sources of {source}")


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description="Pin and verify the Swift bundle.")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("pin", "status", "verify"):
        command = commands.add_parser(name)
        command.add_argument("root", nargs="?", type=Path, default=platforms.ROOT)
        command.add_argument("--version", required=True)
    commands.choices["pin"].add_argument("--checksum", required=True)
    commands.choices["status"].add_argument("--require-pin", action="store_true")
    commands.choices["verify"].add_argument("--bundle", required=True, type=Path)
    arguments = parser.parse_args(argv)
    try:
        if arguments.command == "pin":
            pin(arguments.root, arguments.version, arguments.checksum)
        elif arguments.command == "status":
            status(arguments.root, arguments.version, require=arguments.require_pin)
        else:
            verify(arguments.root, arguments.version, arguments.bundle)
    except (OSError, SwiftError, ValueError, KeyError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
