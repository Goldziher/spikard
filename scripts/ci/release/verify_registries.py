"""Check that each registry serves one exact version, with every platform artifact in platforms.toml.

usage: verify_registries.py --version 1.2.3 --plan [--stage registry,release]
       verify_registries.py --version 1.2.3 [--wait-minutes 30] [--stage registry] [registry ...]

The version is the workspace version. Each registry is asked for the version its binding publishes: see tier_versions.py.
A pre-release is not on Homebrew, so that registry is left out for one.

--plan validates the version and writes `version` and `registries` (a JSON list) to GITHUB_OUTPUT. Otherwise each
registry is polled until it is complete or the wait is over. `<registry>=true` goes to GITHUB_OUTPUT as soon as the
version itself resolves, so a job that installs from that registry can run even when one platform artifact is
missing. Exits 1 when anything is missing, and when nothing was examined.
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from fnmatch import fnmatchcase
from pathlib import Path
from typing import NamedTuple

import platforms
import tier_versions

HTTP_NOT_FOUND = (404, 410)
REQUEST_SECONDS = 30
POLL_SECONDS = 30
# publish.yaml leaves these out for a pre-release: the tap has one formula, which must stay the stable version. ~keep
STABLE_ONLY = frozenset({"homebrew"})
DEFAULT_WAIT_MINUTES = 30
GITHUB_API = "https://api.github.com"
USER_AGENT = "release-verification"


class RegistryError(RuntimeError):
    """The registry gave no usable answer, which says nothing about the package."""


class Item(NamedTuple):
    """One thing a registry must serve. `version` marks the items that make the version installable."""

    name: str
    served: bool
    version: bool = True


Fetch = Callable[[str], bytes | None]


def fetch(url: str) -> bytes | None:
    """The body of a URL, or None when the registry says it does not exist."""
    headers = {"User-Agent": USER_AGENT, "Cache-Control": "no-cache"}
    token = os.environ.get("GH_TOKEN")
    if token and url.startswith(f"{GITHUB_API}/"):
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(url, headers=headers)  # noqa: S310
    try:
        with urllib.request.urlopen(request, timeout=REQUEST_SECONDS) as response:  # noqa: S310
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code in HTTP_NOT_FOUND:
            return None
        raise RegistryError(f"{url} answered HTTP {error.code}") from error
    except (OSError, http.client.HTTPException) as error:
        raise RegistryError(f"{url} could not be read: {error}") from error


def fetch_json(get: Fetch, url: str) -> dict | list | None:
    """The parsed body, or None when the URL does not exist."""
    body = get(url)
    if body is None:
        return None
    try:
        return json.loads(body)
    except ValueError as error:
        raise RegistryError(f"{url} did not answer with JSON") from error


def check_pypi(get: Fetch, registry: platforms.Registry, version: str, matrix: platforms.Matrix) -> list[Item]:
    """The version, its sdist and one wheel per target."""
    package, wanted = registry.packages[0], platforms.pypi_version(version)
    release = fetch_json(get, f"https://pypi.org/pypi/{package}/{wanted}/json")
    files = [file["filename"] for file in release["urls"]] if release else []
    items = [
        Item(f"{package} {wanted}", bool(files)),
        Item("source distribution", any(name.endswith(".tar.gz") for name in files), version=False),
    ]
    for target in matrix.bindings[registry.binding].targets:
        pattern = f"*-{target.names['wheel']}.whl"
        items.append(Item(f"wheel {pattern}", any(fnmatchcase(name, pattern) for name in files), version=False))
    return items


def check_npm(get: Fetch, registry: platforms.Registry, version: str, matrix: platforms.Matrix) -> list[Item]:
    """The version, one platform package per target, and the list that makes npm install them."""
    package = registry.packages[0]

    def manifest(name: str) -> dict | None:
        return fetch_json(get, f"https://registry.npmjs.org/{urllib.parse.quote(name, safe='@')}/{version}")

    main = manifest(package)
    items = [Item(f"{package} {version}", main is not None)]
    if registry.binding:
        listed = (main or {}).get("optionalDependencies", {})
        for target in matrix.bindings[registry.binding].targets:
            name = f"{package}-{target.names['node']}"
            items.append(Item(f"{name} {version}", manifest(name) is not None, version=False))
            items.append(Item(f"optional dependency {name}", listed.get(name) == version, version=False))
    return items


def check_rubygems(get: Fetch, registry: platforms.Registry, version: str, matrix: platforms.Matrix) -> list[Item]:
    """The source gem and one platform gem per target."""
    package, wanted = registry.packages[0], platforms.gem_version(version)
    gems = fetch_json(get, f"https://rubygems.org/api/v1/versions/{package}.json") or []
    served = {gem["platform"] for gem in gems if gem["number"] == wanted}
    wanted_platforms = [target.names["gem"] for target in matrix.bindings[registry.binding].targets]
    return [
        Item(f"{package} {wanted} source gem", "ruby" in served),
        *(Item(f"{package} {wanted} {name}", name in served, version=False) for name in wanted_platforms),
    ]


def check_packagist(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The version of every package, from the metadata Composer reads."""
    items = []
    for package in registry.packages:
        metadata = fetch_json(get, f"https://repo.packagist.org/p2/{package}.json") or {"packages": {package: []}}
        versions = {entry.get("version", "").removeprefix("v") for entry in metadata["packages"][package]}
        items.append(Item(f"{package} {version}", version in versions))
    return items


def check_crates(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """Every crate, from the index cargo reads."""
    items = []
    for crate in registry.packages:
        body = get(f"https://index.crates.io/{crate[:2]}/{crate[2:4]}/{crate}") or b""
        entries = [json.loads(line) for line in body.splitlines()]
        wanted = registry.version_of(crate, version)
        items.append(Item(f"{crate} {wanted}", any(e["vers"] == wanted and not e["yanked"] for e in entries)))
    return items


def check_hex(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The version."""
    package = registry.packages[0]
    release = fetch_json(get, f"https://hex.pm/api/packages/{package}/releases/{version}")
    return [Item(f"{package} {version}", release is not None)]


def check_go(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The module version, from the proxy the go command reads."""
    module = registry.packages[0]
    escaped = "".join(f"!{letter.lower()}" if letter.isupper() else letter for letter in module)
    info = fetch_json(get, f"https://proxy.golang.org/{escaped}/@v/v{version}.info")
    return [Item(f"{module} v{version}", info is not None)]


def check_maven(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The POM, from the repository that Maven and Gradle read."""
    group, artifact = registry.packages[0].split(":")
    path = f"{group.replace('.', '/')}/{artifact}/{version}/{artifact}-{version}.pom"
    return [Item(f"{registry.packages[0]} {version}", get(f"https://repo1.maven.org/maven2/{path}") is not None)]


def check_nuget(get: Fetch, registry: platforms.Registry, version: str, matrix: platforms.Matrix) -> list[Item]:
    """The package and one runtime package per RID."""
    package = registry.packages[0]

    def served(name: str) -> bool:
        index = fetch_json(get, f"https://api.nuget.org/v3-flatcontainer/{name.lower()}/index.json")
        return index is not None and version in index["versions"]

    items = [Item(f"{package} {version}", served(package))]
    for target in matrix.bindings[registry.binding].targets:
        name = f"{package}.runtime.{target.names['nuget']}"
        items.append(Item(f"{name} {version}", served(name), version=False))
    return items


def check_pub(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The version."""
    package = registry.packages[0]
    metadata = fetch_json(get, f"https://pub.dev/api/packages/{package}") or {"versions": []}
    return [Item(f"{package} {version}", any(entry["version"] == version for entry in metadata["versions"]))]


def check_github_release(
    get: Fetch, registry: platforms.Registry, version: str, matrix: platforms.Matrix
) -> list[Item]:
    """The published release and every file attached to it."""
    release = fetch_json(get, f"{GITHUB_API}/repos/{registry.packages[0]}/releases/tags/v{version}")
    attached = {asset["name"] for asset in release["assets"]} if release else set()
    wanted = [template.format(version=version) for template in registry.assets]
    for binding in matrix.bindings.values():
        wanted += platforms.expand_assets(binding, version)
    return [
        Item(f"release v{version}", release is not None),
        *(Item(name, name in attached, version=False) for name in wanted),
    ]


def check_swift_branch(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The branch SwiftPM resolves."""
    branch = f"release/swift/{version}"
    quoted = urllib.parse.quote(branch, safe="")
    found = fetch_json(get, f"{GITHUB_API}/repos/{registry.packages[0]}/branches/{quoted}")
    return [Item(f"branch {branch}", found is not None)]


def check_homebrew(get: Fetch, registry: platforms.Registry, version: str, _: platforms.Matrix) -> list[Item]:
    """The tag the formula builds."""
    formula = get(f"https://raw.githubusercontent.com/{registry.packages[0]}/HEAD/Formula/spikard.rb") or b""
    return [Item(f"formula for v{version}", f'"v{version}"'.encode() in formula)]


CHECKS: dict[str, Callable[[Fetch, platforms.Registry, str, platforms.Matrix], list[Item]]] = {
    "crates": check_crates,
    "github-release": check_github_release,
    "go": check_go,
    "hex": check_hex,
    "homebrew": check_homebrew,
    "maven": check_maven,
    "npm": check_npm,
    "nuget": check_nuget,
    "packagist": check_packagist,
    "pub": check_pub,
    "pypi": check_pypi,
    "rubygems": check_rubygems,
    "swift-branch": check_swift_branch,
}


def poll(check: Callable[[], list[Item]], wait_seconds: float) -> list[Item] | None:
    """Repeat a check until every item is served or the wait is over; None when the registry never answered."""
    deadline = time.monotonic() + wait_seconds
    items = None
    while True:
        try:
            items = check()
            missing = sum(not item.served for item in items)
            print(f"  {len(items) - missing} of {len(items)} served", flush=True)
            if items and not missing:
                return items
        except RegistryError as error:
            print(f"  {error}", flush=True)
        if time.monotonic() + POLL_SECONDS > deadline:
            return items
        time.sleep(POLL_SECONDS)


def write_output(name: str, value: str) -> None:
    """Set one step output; does nothing outside GitHub Actions."""
    path = os.environ.get("GITHUB_OUTPUT")
    if path:
        with Path(path).open("a", encoding="utf-8") as file:
            file.write(f"{name}={value}\n")


def verify(registry: platforms.Registry, version: str, matrix: platforms.Matrix, wait_seconds: float) -> list[str]:
    """Check one registry, print each item and return what is missing."""
    print(f"{registry.key}: {', '.join(registry.packages)} at {version}")
    items = poll(lambda: CHECKS[registry.kind](fetch, registry, version, matrix), wait_seconds)
    if not items:
        return [f"{registry.key}: the registry gave no usable answer"]
    for item in items:
        print(f"  {'found  ' if item.served else 'MISSING'} {item.name}")
    if all(item.served for item in items if item.version):
        write_output(registry.key, "true")
    return [f"{registry.key}: {item.name} is not served" for item in items if not item.served]


def main(argv: list[str]) -> int:
    """Validate the version, then plan or verify."""
    parser = argparse.ArgumentParser(description="Check that the registries serve a version.")
    parser.add_argument("registries", nargs="*", help="registry names from platforms.toml; all when omitted")
    parser.add_argument("--version", required=True)
    parser.add_argument("--wait-minutes", type=float, default=DEFAULT_WAIT_MINUTES)
    parser.add_argument("--stage", default="", help="only the registries of these comma-separated stages")
    parser.add_argument("--plan", action="store_true", help="write the version and the registry list, check nothing")
    arguments = parser.parse_args(argv)
    if not platforms.VERSION.fullmatch(arguments.version):
        print("::error::the version must look like 1.2.3 or 1.2.3-rc.4", file=sys.stderr)
        return 1
    try:
        tier_versions.published_versions(arguments.version)
    except tier_versions.TierError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    matrix = platforms.load()
    names = arguments.registries or list(matrix.registries)
    if unknown := sorted(set(names) - matrix.registries.keys()):
        print(f"::error::unknown registries: {', '.join(unknown)}", file=sys.stderr)
        return 1
    if "-" in arguments.version:
        skipped = [name for name in names if name in STABLE_ONLY]
        names = [name for name in names if name not in STABLE_ONLY]
        print(f"{arguments.version} is a pre-release, so these are not checked: {', '.join(skipped) or 'none'}")
    stages = [stage for stage in arguments.stage.split(",") if stage] or list(platforms.STAGES)
    names = [name for name in names if matrix.registries[name].stage in stages]
    if set(stages) - set(platforms.STAGES) or not names:
        print(f"::error::no registry is in the stages {', '.join(stages)}", file=sys.stderr)
        return 1
    if arguments.plan:
        print(f"version {arguments.version}, {len(names)} registries: {', '.join(names)}")
        write_output("version", arguments.version)
        write_output("registries", json.dumps(names))
        return 0
    missing = []
    for name in names:
        wanted = tier_versions.registry_version(name, arguments.version)
        missing += verify(matrix.registries[name], wanted, matrix, arguments.wait_minutes * 60)
    for problem in missing:
        print(f"::error::{problem}", file=sys.stderr)
    print(f"checked {len(names)} registries for {arguments.version}, {len(missing)} items missing")
    return 1 if missing else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
