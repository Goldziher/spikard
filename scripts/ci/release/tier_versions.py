"""Derive the version each binding publishes from the workspace version and the binding's tier (ADR 0026).

usage: tier_versions.py write LANGUAGE [...]
       tier_versions.py version LANGUAGE [--version 1.2.3]
       tier_versions.py check

The tiers are the `tier` fields of `[crates.readme.languages.*]` in alef.toml. From 1.0.0, a Tier 2 or Tier 3 binding
publishes 1.2.3 as 1.2.3-rc.100. Every registry knows the label `rc`, and 100 sorts after every real release candidate
and before 1.2.3; the patch number advances it. A workspace version that is a pre-release is published as it is, and so
is every version before 1.0.0.

alef writes one version into every manifest, so the committed manifests carry the workspace version. `write` stamps the
version of the named bindings into the checkout of a release job; a second run changes nothing. `version` prints one
version.

`check` compares the committed manifests with the workspace version. It then stamps a copy of them as 1.0.0 and
requires the marker on every Tier 2 and Tier 3 manifest and none on the others. It prints how many manifests it
examined, and fails when that is not EXPECTED_MANIFESTS.
"""

from __future__ import annotations

import argparse
import re
import shutil
import sys
import tempfile
import tomllib
from pathlib import Path
from typing import NamedTuple

import changelog
import platforms

MARKER = 100
FIRST_MARKED = (1, 0, 0)
STABLE_TIER = 1
TIERS = (1, 2, 3)
TABLE = "alef.toml"
SIMULATED = "1.0.0"
ANY_VERSION = r"(?P<version>[0-9][0-9A-Za-z.-]*)"
MIX_VERSION = r"Mix\.Project\.config\(\)\[:version\]"
EXPECTED_MANIFESTS = 19


class TierError(ValueError):
    """A version cannot be derived, or a manifest carries another one."""


class Manifest(NamedTuple):
    """One place that holds a version. `language` is None for the Rust workspace."""

    language: str | None
    path: str
    pattern: str


class Pin(NamedTuple):
    """An expression that names the GitHub release of the workspace version, not the package version."""

    language: str
    path: str
    pattern: str
    replacement: str


MANIFESTS = (
    Manifest(None, "Cargo.toml", rf'(?m)^\[workspace\.package\]\nversion = "{ANY_VERSION}"'),
    Manifest(None, "crates/spikard-php/Cargo.toml", rf'(?m)^version = "{ANY_VERSION}"'),
    Manifest(None, "crates/spikard-wasm/Cargo.toml", rf'(?m)^version = "{ANY_VERSION}"'),
    Manifest("python", "packages/python/pyproject.toml", rf'(?m)^version = "{ANY_VERSION}"'),
    Manifest("typescript", "crates/spikard-node/package.json", rf'(?m)^  "version": "{ANY_VERSION}"'),
    Manifest("ruby", "packages/ruby/lib/spikard/version.rb", rf'VERSION = "{ANY_VERSION}"'),
    Manifest("ruby", "packages/ruby/spikard.gemspec", rf'(?m)^  spec\.version = "{ANY_VERSION}"'),
    Manifest("elixir", "packages/elixir/mix.exs", rf'(?m)^\s+version: "{ANY_VERSION}"'),
    Manifest("java", "packages/java/pom.xml", rf"<artifactId>spikard</artifactId>\n  <version>{ANY_VERSION}</version>"),
    Manifest("kotlin", "packages/kotlin/build.gradle.kts", rf'(?m)^version = "{ANY_VERSION}"'),
    Manifest(
        "kotlin_android",
        "packages/kotlin-android/src/main/kotlin/dev/spikard/android/build.gradle.kts",
        rf'(?m)^\s+version = "{ANY_VERSION}"',
    ),
    Manifest("csharp", "packages/csharp/Spikard/Spikard.csproj", rf"<Version>{ANY_VERSION}</Version>"),
    Manifest(
        "csharp",
        "packages/csharp/Spikard/Spikard.csproj",
        rf"<InformationalVersion>{ANY_VERSION}</InformationalVersion>",
    ),
    Manifest("csharp", "packages/csharp/Spikard.Runtime/Spikard.Runtime.csproj", rf"<Version>{ANY_VERSION}</Version>"),
    Manifest(
        "csharp",
        "packages/csharp/Spikard.Runtime/Spikard.Runtime.csproj",
        rf"<InformationalVersion>{ANY_VERSION}</InformationalVersion>",
    ),
    Manifest("dart", "packages/dart/pubspec.yaml", rf"(?m)^version: {ANY_VERSION}$"),
    Manifest("zig", "packages/zig/build.zig.zon", rf'(?m)^    \.version = "{ANY_VERSION}"'),
    Manifest("wasm", "crates/spikard-wasm/package.json", rf'(?m)^  "version": "{ANY_VERSION}"'),
    Manifest(None, "packages/elixir/native/spikard_nif/Cargo.toml", rf'(?m)^version = "{ANY_VERSION}"'),
)
NATIVE_EX = "packages/elixir/lib/spikard/native.ex"
# The NIF archives are on the release of the workspace version and carry it in their names. ~keep
PINS = (
    Pin("elixir", NATIVE_EX, rf"/download/v#\{{{MIX_VERSION}\}}", "/download/v{version}"),
    Pin("elixir", NATIVE_EX, rf"version: {MIX_VERSION}", 'version: "{version}"'),
)
# Their registry reads the git tag or the release assets of the workspace version, so no file can carry a marker. ~keep
UNMARKED = {
    "ffi": "the archives are assets of the GitHub release",
    "go": "the module tag packages/go/v<version> carries the marker",
    "php": "Packagist reads the version from the release tag",
    "swift": "SwiftPM reads the version from the release tag",
}
TAG_VERSIONED = ("ffi", "php", "swift")
REGISTRY_LANGUAGES = {
    "go": "go",
    "hex": "elixir",
    "maven-android": "kotlin_android",
    "maven-java": "java",
    "maven-kotlin": "kotlin",
    "npm": "typescript",
    "npm-wasm": "wasm",
    "nuget": "csharp",
    "pub": "dart",
    "pypi": "python",
    "rubygems": "ruby",
}
LANGUAGES = tuple(sorted({entry.language for entry in MANIFESTS if entry.language} | UNMARKED.keys()))
# The keys of platforms.toml that differ from the ones of alef.toml. ~keep
PLATFORM_KEYS = {"node": "typescript", "c-ffi": "ffi"}


def tiers(root: Path = platforms.ROOT) -> dict[str, int]:
    """The tier of every binding."""
    readme = tomllib.loads((root / TABLE).read_text(encoding="utf-8")).get("crates", {})
    # `[[crates]]` is an array of tables in alef.toml. ~keep
    entries = readme if isinstance(readme, list) else [readme]
    languages = {key: value for entry in entries for key, value in entry.get("readme", {}).get("languages", {}).items()}
    table = {language: languages.get(language, {}).get("tier") for language in LANGUAGES}
    unknown = sorted(language for language, tier in table.items() if tier not in TIERS)
    if unknown:
        raise TierError(f"{TABLE} has no tier 1, 2 or 3 for {', '.join(unknown)}")
    extra = sorted(key for key, value in languages.items() if "tier" in value and key not in LANGUAGES)
    if extra:
        raise TierError(f"{TABLE} has a tier for {', '.join(extra)}, which tier_versions.py does not know")
    return table


def needs_marker(version: str) -> bool:
    """Whether Tier 2 and Tier 3 publish this version under another one."""
    if not platforms.VERSION.fullmatch(version):
        raise TierError(f"the version must look like 1.2.3 or 1.2.3-rc.4, not {version}")
    release, _, number = platforms.split_prerelease(version)
    if number and int(number) >= MARKER:
        raise TierError(f"{version} is not a workspace version: numbers from {MARKER} mark Tier 2 and Tier 3 packages")
    return not number and tuple(map(int, release.split("."))) >= FIRST_MARKED


def tier_version(version: str, tier: int) -> str:
    """The version a binding of the tier publishes."""
    return f"{version}-rc.{MARKER}" if needs_marker(version) and tier != STABLE_TIER else version


def published_versions(version: str, root: Path = platforms.ROOT) -> dict[str, str]:
    """The version each binding publishes. The table is read only when a version depends on it."""
    if not needs_marker(version):
        return dict.fromkeys(LANGUAGES, version)
    table = tiers(root)
    return {
        language: version if language in TAG_VERSIONED else tier_version(version, table[language])
        for language in LANGUAGES
    }


def registry_version(registry: str, version: str, root: Path = platforms.ROOT) -> str:
    """The version a registry of platforms.toml serves for a workspace version."""
    language = REGISTRY_LANGUAGES.get(registry)
    return published_versions(version, root)[language] if language else version


def read_version(root: Path, manifest: Manifest) -> str:
    """The version in a manifest, which must hold exactly one."""
    found = re.findall(manifest.pattern, (root / manifest.path).read_text(encoding="utf-8"))
    if len(found) != 1:
        raise TierError(f"{manifest.path}: expected one version, found {len(found)}")
    return found[0]


def write_manifest(root: Path, manifest: Manifest, workspace: str, wanted: str) -> bool:
    """Set the version of a manifest; returns whether it changed."""
    current = read_version(root, manifest)
    if current not in {workspace, wanted}:
        raise TierError(f"{manifest.path} has the version {current}, not {workspace}")
    if current == wanted:
        return False
    path = root / manifest.path
    text = path.read_text(encoding="utf-8")
    match = re.search(manifest.pattern, text)
    path.write_text(text[: match.start("version")] + wanted + text[match.end("version") :], encoding="utf-8")
    return True


def write_pin(root: Path, pin: Pin, workspace: str) -> bool:
    """Replace a computed version by the workspace version; returns whether it changed."""
    path = root / pin.path
    text = path.read_text(encoding="utf-8")
    replacement = pin.replacement.format(version=workspace)
    changed, count = re.subn(pin.pattern, lambda _: replacement, text)
    if count > 1 or (not count and text.count(replacement) != 1):
        raise TierError(f"{pin.path}: expected one `{replacement}` or the expression it replaces")
    if count:
        path.write_text(changed, encoding="utf-8")
    return bool(count)


def stamp(root: Path, workspace: str, languages: tuple[str, ...], versions: dict[str, str]) -> int:
    """Write the versions of the named bindings; returns the number of edits."""
    edits = 0
    for language in languages:
        manifests = [entry for entry in MANIFESTS if entry.language == language]
        if not manifests:
            raise TierError(f"{language} has no manifest: {UNMARKED.get(language, 'unknown binding')}")
        edits += sum(write_manifest(root, entry, workspace, versions[language]) for entry in manifests)
        if versions[language] != workspace:
            edits += sum(write_pin(root, pin, workspace) for pin in PINS if pin.language == language)
    return edits


def wrong_manifests(root: Path, workspace: str, versions: dict[str, str]) -> list[str]:
    """Every manifest that does not carry the version its binding publishes."""
    errors = []
    for manifest in MANIFESTS:
        wanted = versions[manifest.language] if manifest.language else workspace
        found = read_version(root, manifest)
        if found == wanted:
            continue
        marker = " without the pre-release marker" if found == workspace else ""
        errors.append(f"{manifest.path} has the version {found}{marker}, expected {wanted}")
    return errors


def simulate(root: Path, table: dict[str, int]) -> list[str]:
    """Stamp a copy of the manifests as the version 1.0.0 and check it, before and after."""
    versions = published_versions(SIMULATED, root)
    with tempfile.TemporaryDirectory() as directory:
        copy = Path(directory)
        for path in {entry.path for entry in (*MANIFESTS, *PINS)}:
            (copy / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(root / path, copy / path)
        for manifest in MANIFESTS:
            write_manifest(copy, manifest, read_version(copy, manifest), SIMULATED)
        unstamped = wrong_manifests(copy, SIMULATED, versions)
        marked = [entry for entry in MANIFESTS if entry.language and table[entry.language] != STABLE_TIER]
        if len(unstamped) != len(marked):
            return [f"the check found {len(unstamped)} of {len(marked)} manifests without a marker"]
        languages = tuple(sorted({entry.language for entry in MANIFESTS if entry.language}))
        stamp(copy, SIMULATED, languages, versions)
        errors = wrong_manifests(copy, SIMULATED, versions)
        if repeated := stamp(copy, SIMULATED, languages, versions):
            errors.append(f"a second run changed {repeated} manifests")
    print(f"as {SIMULATED}, {len(marked)} manifests carry the marker and {len(MANIFESTS) - len(marked)} do not")
    return errors


def crates_with_own_version(root: Path) -> list[str]:
    """Every published crate that does not inherit the workspace version."""
    crates = [
        crate
        for entry in platforms.load(root).registries.values()
        if entry.kind == "crates"
        for crate in entry.packages
    ]
    if not crates:
        return ["platforms.toml lists no crates"]
    print(f"{len(crates)} published crates must inherit the workspace version")
    return [
        f"crates/{crate}/Cargo.toml does not inherit the workspace version"
        for crate in crates
        if tomllib.loads((root / f"crates/{crate}/Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
        != {"workspace": True}
    ]


def check(root: Path) -> list[str]:
    """Every disagreement of the committed manifests and of the simulated release."""
    workspace = changelog.workspace_version(root)
    needs_marker(workspace)
    errors = []
    if len(MANIFESTS) != EXPECTED_MANIFESTS:
        errors.append(f"examined {len(MANIFESTS)} manifests, expected {EXPECTED_MANIFESTS}")
    errors += [
        f"{entry.path} has the version {found}, expected {workspace}"
        for entry in MANIFESTS
        if (found := read_version(root, entry)) != workspace
    ]
    errors += crates_with_own_version(root)
    table = tiers(root)
    for key, binding in platforms.load(root).bindings.items():
        language = PLATFORM_KEYS.get(key, key)
        if language in table and binding.tier != table[language]:
            errors.append(f"platforms.toml has {key} in tier {binding.tier}, {TABLE} in tier {table[language]}")
    print(f"examined {len(MANIFESTS)} manifests, expected {EXPECTED_MANIFESTS}, {len(table)} bindings with a tier")
    for language, reason in UNMARKED.items():
        print(f"  {language} has no manifest with a version: {reason}")
    return errors or simulate(root, table)


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description="Derive the published version of each binding from its tier.")
    parser.add_argument("--root", type=Path, default=platforms.ROOT)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("write").add_argument("languages", nargs="+", choices=LANGUAGES)
    show = commands.add_parser("version")
    show.add_argument("language", choices=LANGUAGES)
    show.add_argument("--version")
    commands.add_parser("check")
    arguments = parser.parse_args(argv)
    root = arguments.root
    try:
        workspace = changelog.workspace_version(root)
        if arguments.command == "check":
            errors = check(root)
        elif arguments.command == "version":
            errors = []
            version = published_versions(arguments.version or workspace, root)[arguments.language]
            print(version)
        else:
            errors = []
            versions = published_versions(workspace, root)
            edits = stamp(root, workspace, tuple(arguments.languages), versions)
            for language in arguments.languages:
                print(f"{language}: {versions[language]}")
            print(f"{edits} edits")
    except (TierError, platforms.PlatformError, OSError) as error:
        errors = [str(error)]
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
