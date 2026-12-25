#!/usr/bin/env python3
"""Check and update the pinned documentation UI assets in crates/spikard-http/src/server/docs_ui.rs.

Each asset is one file of an npm package. Its integrity hash is computed from the package tarball on
registry.npmjs.org, after the tarball itself is checked against the hash that the registry publishes for it.

Commands:

  check      download the pinned versions and compare the integrity hashes
  outdated   fail when the pinned major version has a newer release, or a newer major version is not reviewed
  update     pin the newest release in the pinned major version, or the one --pin PACKAGE=VERSION names

`outdated` and `update` skip prereleases, deprecated releases and releases younger than MINIMUM_AGE. `update` never
moves to a new major version, which can change how the page loads the asset: pin it with --pin and look at the page,
or record in REVIEWED_MAJORS that the pin stays.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import io
import json
import re
import sys
import tarfile
import urllib.request
from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any, NamedTuple

SOURCE = Path(__file__).resolve().parents[1] / "crates/spikard-http/src/server/docs_ui.rs"
REGISTRY = "https://registry.npmjs.org"
MINIMUM_AGE = timedelta(days=7)
TIMEOUT_SECONDS = 60
# The newest major version of a package that was reviewed and not pinned. `outdated` fails on a later one. ~keep
REVIEWED_MAJORS = {
    # Version 3 also loads icons from cdn.redocly.com. Both versions load a logo from cdn.redoc.ly. ~keep
    "redoc": 3,
}
ASSET = re.compile(
    r'(?P<head>Asset \{\s*package: "(?P<package>[^"]+)",\s*version: ")(?P<version>[^"]*)'
    r'(?P<middle>",\s*file: "(?P<file>[^"]+)",\s*integrity: ")(?P<integrity>[^"]*)(?P<tail>",\s*\})'
)
# Every `Asset {` except the type and its impl block, so that a constant ASSET does not match is an error. ~keep
CONSTANT = re.compile(r"= Asset \{")
RELEASE = re.compile(r"(\d+)\.(\d+)\.(\d+)")


class AssetError(Exception):
    """The pins cannot be read, or the registry does not have what they name."""


class Pin(NamedTuple):
    """One pinned file."""

    package: str
    version: str
    file: str
    integrity: str


def read_pins(source: str) -> list[Pin]:
    """The pins in the Rust source; an error if there are none or if one has an unexpected layout."""
    pins = [
        Pin(match["package"], match["version"], match["file"], match["integrity"]) for match in ASSET.finditer(source)
    ]
    constants = len(CONSTANT.findall(source))
    if not pins or len(pins) != constants:
        message = f"read {len(pins)} of {constants} assets; the layout of the constants has changed"
        raise AssetError(message)
    return pins


def fetch(url: str) -> bytes:
    """The body of a registry URL."""
    if not url.startswith(f"{REGISTRY}/"):
        message = f"refusing to download from {url}"
        raise AssetError(message)
    with urllib.request.urlopen(url, timeout=TIMEOUT_SECONDS) as response:  # noqa: S310 (the prefix is checked)
        return response.read()


def fetch_metadata(package: str) -> dict[str, Any]:
    """The registry document of a package."""
    return json.loads(fetch(f"{REGISTRY}/{package}"))


def sri(content: bytes, algorithm: str = "sha384") -> str:
    """The Subresource Integrity value of `content`."""
    return f"{algorithm}-{base64.b64encode(hashlib.new(algorithm, content).digest()).decode()}"


def package_files(metadata: dict[str, Any], version: str) -> dict[str, bytes]:
    """The files of a published version, by path in the package."""
    name = metadata["name"]
    if version not in metadata["versions"]:
        message = f"{name} has no version {version!r}"
        raise AssetError(message)
    dist = metadata["versions"][version]["dist"]
    tarball = fetch(dist["tarball"])
    if sri(tarball, "sha512") != dist["integrity"]:
        message = f"the tarball of {name}@{version} does not match the integrity the registry publishes"
        raise AssetError(message)
    files = {}
    with tarfile.open(fileobj=io.BytesIO(tarball), mode="r:gz") as archive:
        for member in archive:
            content = archive.extractfile(member) if member.isfile() else None
            if content is not None:
                files[member.name.partition("/")[2]] = content.read()
    return files


def pinned_integrity(files: dict[str, bytes], pin: Pin, version: str) -> str:
    """The hash of the pinned file in `version`."""
    if pin.file not in files:
        message = f"{pin.package}@{version} has no file {pin.file}"
        raise AssetError(message)
    return sri(files[pin.file])


def version_key(version: str) -> tuple[int, ...] | None:
    """The version as numbers; None for a prerelease."""
    match = RELEASE.fullmatch(version)
    return tuple(map(int, match.groups())) if match else None


def major(version: str) -> int:
    """The major version of a release."""
    return int(version.partition(".")[0])


def newest_releases(metadata: dict[str, Any], current: str, now: datetime) -> tuple[str, str]:
    """The newest eligible release in the major version of `current`, and the newest of all.

    Neither is older than `current`.
    """
    pinned = version_key(current)
    if pinned is None:
        message = f"{metadata['name']} is pinned to {current!r}, which is not a release"
        raise AssetError(message)
    eligible = {pinned: current}
    for version, details in metadata["versions"].items():
        key = version_key(version)
        if key is None or key < pinned or details.get("deprecated"):
            continue
        if now - datetime.fromisoformat(metadata["time"][version]) >= MINIMUM_AGE:
            eligible[key] = version
    return eligible[max(key for key in eligible if key[0] == pinned[0])], eligible[max(eligible)]


def pinned_packages(pins: list[Pin]) -> dict[str, str]:
    """The version of each package; an error if the files of one package have different versions."""
    packages: dict[str, str] = {}
    for pin in pins:
        if packages.setdefault(pin.package, pin.version) != pin.version:
            message = f"{pin.package} is pinned to both {packages[pin.package]} and {pin.version}"
            raise AssetError(message)
    return packages


def check(source: str) -> int:
    """Compare each pinned hash with the published file."""
    pins, failures = read_pins(source), 0
    for package, version in pinned_packages(pins).items():
        files = package_files(fetch_metadata(package), version)
        for pin in (pin for pin in pins if pin.package == package):
            expected = pinned_integrity(files, pin, version)
            matches = pin.integrity == expected
            failures += not matches
            print(f"{package}@{version}/{pin.file}: {'ok' if matches else f'expected {expected}'}")
    print(f"{len(pins)} assets checked, {failures} wrong")
    return int(failures > 0)


def outdated(source: str, now: datetime) -> int:
    """Report newer releases; fail when one is in the pinned major version or in an unreviewed one."""
    packages, stale = pinned_packages(read_pins(source)), 0
    for package, version in packages.items():
        same_major, newest = newest_releases(fetch_metadata(package), version, now)
        reviewed = max(major(version), REVIEWED_MAJORS.get(package, 0))
        unreviewed = major(newest) > reviewed
        stale += same_major != version or unreviewed
        print(f"{package}: pinned {version}, newest in this major version {same_major}, newest {newest}")
        if unreviewed:
            print(f"{package}: major version {major(newest)} is not reviewed; pin it or add it to REVIEWED_MAJORS")
    print(f"{len(packages)} packages checked, {stale} outdated")
    return int(stale > 0)


def update(source: str, now: datetime, requested: dict[str, str]) -> str:
    """The source with new versions and hashes."""
    pins = read_pins(source)
    packages = pinned_packages(pins)
    if unknown := requested.keys() - packages.keys():
        message = f"not a pinned package: {', '.join(sorted(unknown))}"
        raise AssetError(message)
    new: dict[tuple[str, str], tuple[str, str]] = {}
    for package, current in packages.items():
        metadata = fetch_metadata(package)
        version = requested.get(package) or newest_releases(metadata, current, now)[0]
        files = package_files(metadata, version)
        for pin in (pin for pin in pins if pin.package == package):
            new[package, pin.file] = (version, pinned_integrity(files, pin, version))
        print(f"{package}: {current} -> {version}")

    def rewrite(match: re.Match[str]) -> str:
        version, integrity = new[match["package"], match["file"]]
        return f"{match['head']}{version}{match['middle']}{integrity}{match['tail']}"

    return ASSET.sub(rewrite, source)


def parse_pin(value: str) -> tuple[str, str]:
    """`PACKAGE=VERSION` as a pair."""
    package, _, version = value.partition("=")
    if not package or version_key(version) is None:
        message = f"{value!r} is not PACKAGE=VERSION with an exact release"
        raise argparse.ArgumentTypeError(message)
    return package, version


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check")
    commands.add_parser("outdated")
    updater = commands.add_parser("update")
    updater.add_argument("--pin", action="append", default=[], type=parse_pin, metavar="PACKAGE=VERSION")
    arguments = parser.parse_args(argv)

    source, now = SOURCE.read_text(encoding="utf-8"), datetime.now(UTC)
    try:
        if arguments.command == "check":
            return check(source)
        if arguments.command == "outdated":
            return outdated(source, now)
        SOURCE.write_text(update(source, now, dict(arguments.pin)), encoding="utf-8")
    except (AssetError, OSError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
