#!/usr/bin/env python3
"""Check that the spikard dependency of every scaffolded project exists in its registry.

Scaffolds one project per language with the given `spikard` binary, reads the dependency from the
generated manifest, and asks the registry for that package. With `--names-only` the package has to exist,
which a pull request requires: the version of the checkout is not published yet. Without it the registry
also has to serve that version, which the published-package tests require after a release. It needs
network access.

A registry that does not answer is asked again, and is then reported as UNANSWERED, which says nothing
about the package.

Exits 1 when a package or version is missing or no language was examined, and 2 when the only problem is
a registry that did not answer.

Usage:
    python3 crates/spikard-cli/scripts/check_scaffold_registry.py [--names-only] <path to spikard>
"""

import argparse
import http.client
import json
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from pathlib import Path
from typing import NamedTuple

TIMEOUT_SECONDS = 30
USER_AGENT = "scaffold-registry-check"
ATTEMPTS = 4
RETRY_SECONDS = 5
HTTP_NOT_FOUND = (404, 410)
RESOLVED, MISSING, UNANSWERED = "resolved", "MISSING", "UNANSWERED"
EXIT_MISSING, EXIT_UNANSWERED = 1, 2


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


def ask(scaffold: Scaffold, package: str) -> list[str] | None:
    """Return the published versions, or `None` if the registry has no such package.

    A registry that does not answer is asked `ATTEMPTS` times; the last error is raised.
    """
    for attempt in range(1, ATTEMPTS + 1):
        try:
            return published_versions(scaffold, package)
        except urllib.error.HTTPError as error:
            if error.code in HTTP_NOT_FOUND:
                return None
            if attempt == ATTEMPTS:
                raise
        except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError):
            if attempt == ATTEMPTS:
                raise
        time.sleep(RETRY_SECONDS * attempt)
    raise AssertionError("unreachable")


def check(language: str, package: str, version: str | None) -> tuple[str, str]:
    """Return the result for a dependency and what to say about it. Without a version only the name is checked."""
    try:
        versions = ask(SCAFFOLDS[language], package)
    except (OSError, http.client.HTTPException, ValueError, KeyError, TypeError) as error:
        return UNANSWERED, f"the registry did not answer for {package} after {ATTEMPTS} attempts: {error}"
    if versions is None:
        return MISSING, f"the registry has no package {package}"
    if version is None:
        return RESOLVED, f"{package} exists"
    if comparable(version) not in {comparable(published) for published in versions}:
        return MISSING, f"{package} is published, but not in version {version}"
    return RESOLVED, f"{package} {version} resolves"


def main(argv: list[str] | None = None) -> int:
    """Check every scaffolded language and report all problems."""
    parser = argparse.ArgumentParser(description="Check scaffolded spikard dependencies against their registries.")
    parser.add_argument("binary", type=Path, help="path to the spikard binary")
    parser.add_argument("--names-only", action="store_true", help="check that the package exists, not its version")
    arguments = parser.parse_args(argv)
    binary = arguments.binary.resolve()

    results = []
    with tempfile.TemporaryDirectory() as directory:
        for language, scaffold in SCAFFOLDS.items():
            package, version = scaffolded_dependency(binary, language, scaffold, Path(directory))
            result, message = check(language, package, None if arguments.names_only else version)
            results.append(result)
            sys.stdout.write(f"{language}: {result}: {message}\n")
            # ~keep An annotation shows on the run page, so that an outage is not read as a wrong name.
            if result != RESOLVED:
                sys.stdout.write(f"::error title=Scaffold dependency {result}::{language}: {message}\n")
    missing, unanswered = results.count(MISSING), results.count(UNANSWERED)
    sys.stdout.write(f"examined {len(results)} languages: {missing} missing, {unanswered} unanswered\n")
    if missing or not results:
        return EXIT_MISSING
    return EXIT_UNANSWERED if unanswered else 0


if __name__ == "__main__":
    raise SystemExit(main())
