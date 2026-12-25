#!/usr/bin/env python3
"""Check that the spikard dependency of every scaffolded project exists in its registry.

Scaffolds one project per language with the given `spikard` binary, reads the dependency from the
generated manifest, and asks the registry for that package and version. It needs network access, and it
fails for a version that is not published yet, so CI runs it as a non-blocking job until then.

Usage:
    python3 crates/spikard-cli/scripts/check_scaffold_registry.py <path to spikard>
"""

import argparse
import json
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import NamedTuple

TIMEOUT_SECONDS = 30
USER_AGENT = "scaffold-registry-check"


class Scaffold(NamedTuple):
    """How one language names its dependency and lists published versions."""

    manifest: str
    dependency: re.Pattern[str]
    url: str
    versions: Callable[[dict, str], list[str]]


SCAFFOLDS = {
    "python": Scaffold(
        "pyproject.toml",
        re.compile(r'^\s*"(?P<package>[^"]*spikard[^">]*)>=(?P<version>[^"]+)",$', re.MULTILINE),
        "https://pypi.org/pypi/{package}/json",
        lambda document, _: list(document["releases"]),
    ),
    "typescript": Scaffold(
        "package.json",
        re.compile(r'^\s*"(?P<package>[^"]*spikard[^"]*)": "\^(?P<version>[^"]+)",?$', re.MULTILINE),
        "https://registry.npmjs.org/{package}",
        lambda document, _: list(document["versions"]),
    ),
    "rust": Scaffold(
        "Cargo.toml",
        re.compile(r'^(?P<package>[\w-]*spikard[\w-]*) = "(?P<version>[^"]+)"$', re.MULTILINE),
        "https://crates.io/api/v1/crates/{package}",
        lambda document, _: [version["num"] for version in document["versions"]],
    ),
    "ruby": Scaffold(
        "Gemfile",
        re.compile(r'^gem "(?P<package>[^"]*spikard[^"]*)", "~> (?P<version>[^"]+)"$', re.MULTILINE),
        "https://rubygems.org/api/v1/versions/{package}.json",
        lambda document, _: [version["number"] for version in document],
    ),
    "php": Scaffold(
        "composer.json",
        re.compile(r'^\s*"(?P<package>[^"]*spikard[^"]*)": "\^(?P<version>[^"]+)",?$', re.MULTILINE),
        "https://repo.packagist.org/p2/{package}.json",
        lambda document, package: [version["version"] for version in document["packages"][package]],
    ),
    "elixir": Scaffold(
        "mix.exs",
        re.compile(r'^\s*\{:(?P<package>\w*spikard\w*), "~> (?P<version>[^"]+)"\},?$', re.MULTILINE),
        "https://hex.pm/api/packages/{package}",
        lambda document, _: [release["version"] for release in document["releases"]],
    ),
}


def comparable(version: str) -> str:
    """Drop the spelling differences between registries, such as `1.0.0-rc.1` and `1.0.0rc1`."""
    return re.sub(r"[-.]?(pre)?[-.]?rc[-.]?", "rc", version.lower().removeprefix("v"))


def scaffolded_dependency(binary: Path, language: str, scaffold: Scaffold, workdir: Path) -> tuple[str, str]:
    """Scaffold a project and return the package and version its manifest asks for."""
    subprocess.run(
        [binary, "init", "demo", "--lang", language, "--root", workdir, "--dir", language],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    manifest = (workdir / language / "demo" / scaffold.manifest).read_text(encoding="utf-8")
    matches = scaffold.dependency.findall(manifest)
    if len(matches) != 1:
        raise SystemExit(f"{language}: {scaffold.manifest} has {len(matches)} spikard dependencies, expected 1")
    return matches[0]


def published_versions(scaffold: Scaffold, package: str) -> list[str]:
    """Return the versions of a package in its registry."""
    # ~keep Packagist paths keep the slash of a vendor prefix; npm scopes need it encoded.
    safe = "/" if "packagist" in scaffold.url else ""
    url = scaffold.url.format(package=urllib.parse.quote(package, safe=safe))
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})  # noqa: S310 - constant https URLs
    with urllib.request.urlopen(request, timeout=TIMEOUT_SECONDS) as response:  # noqa: S310
        return scaffold.versions(json.load(response), package)


def check(language: str, package: str, version: str) -> str | None:
    """Return what is wrong with a dependency, or `None` if its registry can serve it."""
    try:
        versions = published_versions(SCAFFOLDS[language], package)
    except urllib.error.HTTPError as error:
        return f"the registry has no package {package} ({error})"
    except urllib.error.URLError as error:
        return f"could not ask the registry for {package}: {error.reason}"
    if comparable(version) not in {comparable(published) for published in versions}:
        return f"{package} is published, but not in version {version}"
    return None


def main() -> int:
    """Check every scaffolded language and report all problems."""
    parser = argparse.ArgumentParser(description="Check scaffolded spikard dependencies against their registries.")
    parser.add_argument("binary", type=Path, help="path to the spikard binary")
    binary = parser.parse_args().binary.resolve()

    failures = 0
    with tempfile.TemporaryDirectory() as directory:
        for language, scaffold in SCAFFOLDS.items():
            package, version = scaffolded_dependency(binary, language, scaffold, Path(directory))
            problem = check(language, package, version)
            failures += problem is not None
            sys.stdout.write(f"{language}: {problem or f'{package} {version} resolves'}\n")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
