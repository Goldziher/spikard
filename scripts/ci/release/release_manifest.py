"""Check that every file of a release was built, before anything is published.

usage: release_manifest.py --version 1.2.3 --artifacts DIR --assets DIR --subjects FILE

The --artifacts directory holds one directory for each workflow artifact. The expected files follow from
platforms.toml. The check fails when an expected file is missing, empty or present twice, when an unexpected file is
present, when a .sha256 file does not hold the checksum of its archive, and when nothing is expected.

It copies the files of the GitHub release to --assets with a SHA256SUMS file, and writes to --subjects the checksums of
the files this run attests.
"""

from __future__ import annotations

import argparse
import hashlib
import shutil
import sys
from fnmatch import fnmatchcase
from pathlib import Path
from typing import NamedTuple

import platforms
import tier_versions

CHECKSUMS = "SHA256SUMS"
SIDECAR = ".sha256"
SWIFT_BUNDLE = "Spikard-rs.artifactbundle.zip"
DART_ARTIFACT = "release-dart/"
ANDROID_ABIS = ("arm64-v8a", "x86_64")


class Expected(NamedTuple):
    """One file of a release, by the end of its path. `asset` marks the files of the GitHub release."""

    pattern: str
    asset: bool = False


def library(name: str, target: platforms.Target) -> str:
    """The file name of a shared library on a target."""
    if "windows" in target.triple:
        return f"{name}.dll"
    return f"lib{name}.dylib" if "apple" in target.triple else f"lib{name}.so"


def npm_names(matrix: platforms.Matrix, registry: platforms.Registry) -> list[str]:
    """The npm packages of a registry entry, the main package and the platform packages of its binding."""
    main = registry.packages[0]
    platform_packages = [f"{main}-{target.names['node']}" for target in matrix.bindings[registry.binding].targets]
    return [main, *platform_packages]


def npm_file(package: str, version: str) -> str:
    """The name `npm pack` gives an archive."""
    return f"{package.removeprefix('@').replace('/', '-')}-{version}.tgz"


def registry_files(matrix: platforms.Matrix, version: str) -> dict[str, list[str]]:
    """The files each registry of platforms.toml is published from, without the shared files of the GitHub release."""
    bindings, registries = matrix.bindings, matrix.registries
    pypi, gem = platforms.pypi_version(version), platforms.gem_version(version)
    nuget = registries["nuget"].packages[0]
    published = tier_versions.published_versions(version)
    csharp = published["csharp"]
    return {
        "pypi": [
            f"spikard-{pypi}.tar.gz",
            *(f"spikard-{pypi}-*-{target.names['wheel']}.whl" for target in bindings["python"].targets),
        ],
        **{key: [npm_file(name, version) for name in npm_names(matrix, registries[key])] for key in ("npm", "npm-cli")},
        "npm-wasm": [npm_file(name, published["wasm"]) for name in registries["npm-wasm"].packages],
        "rubygems": [
            f"spikard-{gem}.gem",
            *(f"spikard-{gem}-{target.names['gem']}.gem" for target in bindings["ruby"].targets),
        ],
        "crates": [
            f"{crate}-{registries['crates'].version_of(crate, version)}.crate"
            for crate in registries["crates"].packages
        ],
        "hex": [f"{registries['hex'].packages[0]}-{published['elixir']}.tar"],
        "nuget": [
            f"{nuget}.{csharp}.nupkg",
            *(f"{nuget}.runtime.{target.names['nuget']}.{csharp}.nupkg" for target in bindings["csharp"].targets),
        ],
        "maven-java": [f"{t.names['native']}/{library('spikard_ffi', t)}" for t in bindings["java"].targets],
        "maven-android": [f"{abi}/libspikard_jni.so" for abi in ANDROID_ABIS],
        "pub": [
            f"{DART_ARTIFACT}pubspec.yaml",
            *(f"lib/src/native/{t.names['dart']}/{library('spikard_dart', t)}" for t in bindings["dart"].targets),
        ],
    }


def package_files(matrix: platforms.Matrix, version: str) -> list[str]:
    """The files that go to a registry other than the GitHub release."""
    return [name for names in registry_files(matrix, version).values() for name in names]


def release_assets(matrix: platforms.Matrix, version: str) -> list[str]:
    """The files of the GitHub release, without the checksum file that this script writes."""
    names = [template.format(version=version) for template in matrix.registries["github-release"].assets]
    for binding in matrix.bindings.values():
        names += platforms.expand_assets(binding, version)
    return [name for name in names if name != CHECKSUMS]


def expected_files(matrix: platforms.Matrix, version: str) -> list[Expected]:
    """Every file a release consists of."""
    return [
        *(Expected(pattern) for pattern in package_files(matrix, version)),
        *(Expected(name, asset=True) for name in release_assets(matrix, version)),
    ]


def matches(path: str, pattern: str) -> bool:
    """Whether a path is the pattern or ends with it after a slash."""
    return fnmatchcase(f"/{path}", f"*/{pattern}")


def compare(expected: list[Expected], root: Path) -> tuple[dict[Expected, Path], list[str]]:
    """Pair each expected file with the one found, and list every disagreement."""
    files = {path.relative_to(root).as_posix(): path for path in sorted(root.rglob("*")) if path.is_file()}
    pairs, errors = {}, []
    if not expected:
        errors.append("the expected list is empty")
    unmatched = set(files)
    for entry in expected:
        found = [name for name in files if matches(name, entry.pattern)]
        unmatched -= set(found)
        if len(found) != 1:
            errors.append(f"{entry.pattern}: " + (f"built {len(found)} times" if found else "was not built"))
        elif not files[found[0]].stat().st_size:
            errors.append(f"{found[0]}: is empty")
        else:
            pairs[entry] = files[found[0]]
    # The Dart package is a source tree; only its natives and its pubspec are listed. ~keep
    errors += [f"{name}: is not expected" for name in sorted(unmatched) if not name.startswith(DART_ARTIFACT)]
    return pairs, errors


def digest(path: Path) -> str:
    """The SHA-256 of a file, in hexadecimal."""
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def check_sidecars(pairs: dict[Expected, Path]) -> list[str]:
    """List every checksum file that an installer would compare with another archive."""
    built = {entry.pattern: path for entry, path in pairs.items()}
    errors = []
    for name, path in built.items():
        archive = built.get(name.removesuffix(SIDECAR))
        if name.endswith(SIDECAR) and archive:
            recorded = path.read_text(encoding="utf-8", errors="replace").split()[:1]
            if recorded != [digest(archive)]:
                errors.append(f"{name}: does not hold the checksum of {archive.name}")
    return errors


def write_results(pairs: dict[Expected, Path], root: Path, assets: Path, subjects: Path) -> None:
    """Collect the release assets and write both checksum lists."""
    assets.mkdir(parents=True, exist_ok=True)
    sums, attested = [], []
    for entry, path in pairs.items():
        checksum = digest(path)
        # publish-prepare.yaml built and attested the Swift bundle; this run must not claim it. ~keep
        if path.name != SWIFT_BUNDLE:
            attested.append(f"{checksum}  {path.relative_to(root).as_posix()}\n")
        if entry.asset:
            shutil.copy2(path, assets / path.name)
            sums.append(f"{checksum}  {path.name}\n")
    (assets / CHECKSUMS).write_text("".join(sorted(sums, key=lambda line: line.split()[1])), encoding="utf-8")
    attested.append(f"{digest(assets / CHECKSUMS)}  {CHECKSUMS}\n")
    subjects.write_text("".join(attested), encoding="utf-8")


def main(argv: list[str]) -> int:
    """Compare, print what was examined and fail on any disagreement."""
    parser = argparse.ArgumentParser(description="Check the built files of a release against platforms.toml.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--subjects", required=True, type=Path)
    arguments = parser.parse_args(argv)
    if not platforms.VERSION.fullmatch(arguments.version):
        print("::error::the version must look like 1.2.3 or 1.2.3-rc.4", file=sys.stderr)
        return 1
    expected = expected_files(platforms.load(), arguments.version)
    pairs, errors = compare(expected, arguments.artifacts)
    errors += check_sidecars(pairs)
    for entry, path in pairs.items():
        print(f"  {entry.pattern}: {path.relative_to(arguments.artifacts).as_posix()}")
    print(f"expected {len(expected)} files, found {len(pairs)}, {len(errors)} errors")
    if not errors:
        write_results(pairs, arguments.artifacts, arguments.assets, arguments.subjects)
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
