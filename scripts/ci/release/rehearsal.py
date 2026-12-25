"""Rehearse a release against registries that only the runner can reach. release-rehearsal.yaml runs these commands.

usage: rehearsal.py plan
       rehearsal.py build ID
       rehearsal.py count --version 1.2.3 --artifacts DIR
       rehearsal.py count-maven --version 1.2.3 --repository DIR REGISTRY
       rehearsal.py attestations --version 1.2.3 --commit SHA DIR
       rehearsal.py crates DIR
       rehearsal.py swift
       rehearsal.py report

`plan` prints how each registry of platforms.toml is rehearsed. It fails when a registry has no entry in REHEARSALS.
`build` starts publish.yaml by hand, which builds and checks every artifact and never publishes, waits for the run,
and writes its `run_id`, `version` and `versions` to GITHUB_OUTPUT.
`count` compares the number of files of each registry with the number platforms.toml asks for. `count-maven` does the
same for a local Maven repository.
`attestations` verifies that publish.yaml built every file of the directory from the commit.
`crates` unpacks the .crate files into the directory that holds them, and prints a Cargo configuration that uses them
instead of crates.io. The directory must be outside every Cargo workspace.
`swift` makes Package.swift use the unpacked bundle in this checkout, and the Swift test app use this checkout.
`report` reads the results of the other jobs from NEEDS and fails unless each of them succeeded.

`build` and `attestations` need the GitHub CLI, GH_REPO and GH_TOKEN.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import tarfile
import time
from pathlib import Path
from typing import NamedTuple

import changelog
import github
import platforms
import release_manifest
import release_plan
import tier_versions
import verify_registries

WORKFLOW = "publish.yaml"
RUN_LIMIT = 50
POLL_SECONDS = 60
START_ATTEMPTS = 10
WAIT_SECONDS = 330 * 60
LOCAL, DRY_RUN, NONE = "local", "dry-run only", "not rehearsed"


class RehearsalError(RuntimeError):
    """The rehearsal found a problem."""


class Rehearsal(NamedTuple):
    """How a registry is rehearsed, and the job of release-rehearsal.yaml that does it."""

    mode: str
    job: str | None
    how: str


REHEARSALS = {
    "pypi": Rehearsal(LOCAL, "install-python", "a directory index that is the only source of the package"),
    "npm": Rehearsal(LOCAL, "install-npm", "Verdaccio, which does not forward @spikard packages to npm"),
    "npm-cli": Rehearsal(LOCAL, "install-npm", "Verdaccio, which does not forward @spikard packages to npm"),
    "npm-wasm": Rehearsal(LOCAL, "install-npm", "Verdaccio, which does not forward @spikard packages to npm"),
    "rubygems": Rehearsal(LOCAL, "install-ruby", "the gem file, installed before Bundler runs"),
    "packagist": Rehearsal(LOCAL, "install-php", "the PIE archive; Composer has no staging registry"),
    "crates": Rehearsal(LOCAL, "install-rust", "the crate archives in place of crates.io"),
    "hex": Rehearsal(LOCAL, "install-elixir", "the unpacked Hex archive with the packaged native libraries"),
    "go": Rehearsal(LOCAL, "install-go", "cmd/setup against a local server with the release assets"),
    "maven-java": Rehearsal(LOCAL, "install-java", "the local Maven repository; Maven Central has no public staging"),
    "maven-kotlin": Rehearsal(LOCAL, "install-kotlin", "the local Maven repository"),
    "maven-android": Rehearsal(LOCAL, "install-android", "the local Maven repository"),
    "nuget": Rehearsal(LOCAL, "install-csharp", "a directory feed that is the only source of the packages"),
    "pub": Rehearsal(DRY_RUN, "install-dart", "`dart pub publish --dry-run`, then the package by path"),
    "github-release": Rehearsal(LOCAL, "install-zig", "`zig fetch` from a local server with the release assets"),
    "swift": Rehearsal(LOCAL, "install-swift", "the checkout with the built bundle in place of its URL"),
    "homebrew": Rehearsal(NONE, None, "the formula is written after the release and downloads from it"),
}
MAVEN_FILES = {"maven-java": (".jar", ".pom"), "maven-kotlin": (".jar", ".pom"), "maven-android": (".aar", ".pom")}


def summary(text: str) -> None:
    """Print a text, and show it on the page of the run."""
    print(text)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with Path(path).open("a", encoding="utf-8") as file:
            file.write(f"{text}\n")


def plan() -> None:
    """Print the table."""
    registries = platforms.load().registries
    if missing := sorted(registries.keys() ^ REHEARSALS.keys()):
        raise RehearsalError(f"platforms.toml and REHEARSALS disagree about {', '.join(missing)}")
    rows = [f"| {key} | {REHEARSALS[key].mode} | {REHEARSALS[key].how} |" for key in registries]
    summary("\n".join(["| Registry | Rehearsal | How |", "| --- | --- | --- |", *rows, ""]))


def find_run(identifier: str) -> dict | None:
    """The run of publish.yaml whose title holds the identifier."""
    fields = "conclusion,databaseId,displayTitle,headSha,status"
    options = ["--workflow", WORKFLOW, "--event", "workflow_dispatch", "--limit", str(RUN_LIMIT), "--json", fields]
    runs = [run for run in json.loads(github.gh("run", "list", *options)) if f"({identifier})" in run["displayTitle"]]
    return runs[0] if runs else None


def build(identifier: str) -> None:
    """Start publish.yaml, wait until it is done and write what later jobs need."""
    reference, commit = github.environment("GITHUB_REF_NAME"), github.environment("GITHUB_SHA")
    github.gh("workflow", "run", WORKFLOW, "--ref", reference, "-f", f"rehearsal_id={identifier}")
    deadline = time.monotonic() + WAIT_SECONDS
    attempts, run = 0, None
    while run is None or run["status"] != "completed":
        if run is None and (attempts := attempts + 1) > START_ATTEMPTS:
            raise RehearsalError(f"no run of {WORKFLOW} has the identifier {identifier}")
        if time.monotonic() > deadline:
            raise RehearsalError(f"{WORKFLOW} did not finish in {WAIT_SECONDS // 60} minutes")
        time.sleep(POLL_SECONDS)
        run = find_run(identifier)
        print(f"{run['databaseId']}: {run['status']}" if run else "not started", flush=True)
    if run["conclusion"] != "success":
        raise RehearsalError(f"run {run['databaseId']} of {WORKFLOW} ended with {run['conclusion']}")
    # The later jobs read the scripts and manifests of this commit, so the artifacts must be built from it. ~keep
    if run["headSha"] != commit:
        raise RehearsalError(f"{reference} moved: the artifacts are of {run['headSha']}, not of {commit}. Run again.")
    values = release_plan.outputs(changelog.workspace_version(platforms.ROOT))
    results = {
        "run_id": str(run["databaseId"]),
        "version": values["version"],
        "versions": values["versions"],
    }
    for name, value in results.items():
        verify_registries.write_output(name, value)
    summary(f"Rehearsing {values['version']} with the artifacts of run {run['databaseId']}.")


def expected_counts(version: str) -> dict[str, list[str]]:
    """The files of each registry that a build job uploads."""
    matrix = platforms.load()
    expected = release_manifest.registry_files(matrix, version)
    expected["packagist"] = platforms.expand_assets(matrix.bindings["php"], version)
    expected["go"] = platforms.expand_assets(matrix.bindings["go"], version)
    expected["hex"] = [*expected["hex"], *platforms.expand_assets(matrix.bindings["elixir"], version)]
    expected["swift"] = [release_manifest.SWIFT_BUNDLE]
    expected["github-release"] = release_manifest.release_assets(matrix, version)
    return expected


def count(version: str, artifacts: Path) -> None:
    """Compare the files of every registry with platforms.toml."""
    expected = expected_counts(version)
    names = [path.relative_to(artifacts).as_posix() for path in artifacts.rglob("*") if path.is_file()]
    # package-kotlin uploads nothing; its job builds the package and runs count-maven. ~keep
    uncounted = {key for key, entry in REHEARSALS.items() if entry.mode == NONE} | {"maven-kotlin"}
    if missing := sorted(REHEARSALS.keys() - uncounted - expected.keys()):
        raise RehearsalError(f"no expected files are known for {', '.join(missing)}")
    rows, short = [], []
    for registry, patterns in expected.items():
        found = sum(any(release_manifest.matches(name, pattern) for name in names) for pattern in patterns)
        rows.append(f"| {registry} | {len(patterns)} | {found} |")
        if not patterns or found != len(patterns):
            short.append(f"{registry} has {found} of {len(patterns)} files")
    summary("\n".join(["| Registry | Expected files | Found |", "| --- | --- | --- |", *rows, ""]))
    if short:
        raise RehearsalError("; ".join(short))


def count_maven(registry: str, version: str, repository: Path) -> None:
    """Check what a build put into a local Maven repository."""
    group, artifact = platforms.load().registries[registry].packages[0].split(":")
    published = tier_versions.registry_version(registry, version)
    directory = repository / group.replace(".", "/") / artifact / published
    wanted = [f"{artifact}-{published}{suffix}" for suffix in MAVEN_FILES[registry]]
    found = [name for name in wanted if (directory / name).is_file()]
    print(f"{registry}: expected {len(wanted)} files in {directory}, found {len(found)}")
    if found != wanted:
        raise RehearsalError(f"{registry} has no {', '.join(sorted(set(wanted) - set(found)))}")


def verify_attestations(version: str, commit: str, directory: Path) -> None:
    """Verify the attestation of every file of the release."""
    repository = github.environment("GH_REPO")
    expected = release_manifest.expected_files(platforms.load(), version)
    pairs, errors = release_manifest.compare(expected, directory)
    if errors:
        raise RehearsalError("; ".join(errors))
    # publish-prepare.yaml attests a pinned Swift bundle, and github.py swift-bundle verifies it. A bundle that the
    # rehearsal built itself has no attestation. ~keep
    files = [path for path in pairs.values() if path.name != release_manifest.SWIFT_BUNDLE]
    signer = f"{repository}/{github.PUBLISH_WORKFLOW}"
    options = ["--repo", repository, "--signer-workflow", signer, "--source-digest", commit]
    for file in files:
        github.gh("attestation", "verify", str(file), *options)
    summary(f"Verified the attestations of {len(files)} files.")


def unpack_crates(directory: Path) -> str:
    """Unpack every crate and return the Cargo configuration that uses them."""
    # Cargo reads the manifests of all parent directories and refuses a package its workspace does not list. ~keep
    if above := [path for path in directory.resolve().parents if (path / "Cargo.toml").exists()]:
        raise RehearsalError(f"{directory} is below {above[0] / 'Cargo.toml'}; unpack the crates outside the checkout")
    wanted = platforms.load().registries["crates"].packages
    lines = ["[patch.crates-io]"]
    for crate in wanted:
        archives = sorted(directory.glob(f"{crate}-[0-9]*.crate"))
        if len(archives) != 1:
            raise RehearsalError(f"{directory} holds {len(archives)} archives of {crate}")
        with tarfile.open(archives[0]) as archive:
            archive.extractall(directory, filter="data")
        source = (directory / archives[0].stem).resolve()
        if not (source / "Cargo.toml").is_file():
            raise RehearsalError(f"{archives[0].name} has no {archives[0].stem}/Cargo.toml")
        lines.append(f"{crate} = {{ path = {json.dumps(source.as_posix())} }}")
    return "\n".join(lines)


def replace_once(path: Path, pattern: str, replacement: str) -> None:
    """Edit a manifest, which must hold the pattern once."""
    text, found = re.subn(pattern, lambda _: replacement, path.read_text(encoding="utf-8"))
    if found != 1:
        raise RehearsalError(f"{path} must match {pattern} once, found {found}")
    path.write_text(text, encoding="utf-8")


def use_local_swift_package(root: Path) -> None:
    """Point both Swift manifests at local files."""
    # SwiftPM names a package by path after its directory, and the test app calls it `spikard`. ~keep
    if root.name != "spikard":
        raise RehearsalError(f"the checkout must be in a directory named spikard, not {root.name}")
    bundle = release_manifest.SWIFT_BUNDLE.removesuffix(".zip")
    replace_once(root / "Package.swift", r'url: "[^"]*",\s*checksum: "[^"]*"', f'path: "{bundle}"')
    app = root / "test_apps/swift_e2e/Package.swift"
    replace_once(app, r'\.package\(url: "[^"]*/spikard", branch: "[^"]*"\)', '.package(path: "../..")')


def report() -> None:
    """Fail unless every job succeeded."""
    results = {name: job["result"] for name, job in json.loads(github.environment("NEEDS")).items()}
    if missing := sorted({entry.job for entry in REHEARSALS.values() if entry.job} - results.keys()):
        raise RehearsalError(f"the report does not wait for {', '.join(missing)}")
    failed = [f"{name} ({result})" for name, result in results.items() if result != "success"]
    print(f"{len(results) - len(failed)} of {len(results)} jobs succeeded")
    if failed:
        verify_registries.write_output("failed", ", ".join(failed))
        raise RehearsalError(f"these jobs did not succeed: {', '.join(failed)}")


def parse(argv: list[str]) -> argparse.Namespace:
    """Read the command line."""
    parser = argparse.ArgumentParser(description="Rehearse a release against local registries.")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("plan", "swift", "report"):
        commands.add_parser(name)
    commands.add_parser("build").add_argument("identifier")
    counting = commands.add_parser("count")
    counting.add_argument("--version", required=True)
    counting.add_argument("--artifacts", required=True, type=Path)
    maven = commands.add_parser("count-maven")
    maven.add_argument("--version", required=True)
    maven.add_argument("--repository", required=True, type=Path)
    maven.add_argument("registry", choices=MAVEN_FILES)
    attestations = commands.add_parser("attestations")
    attestations.add_argument("--version", required=True)
    attestations.add_argument("--commit", required=True)
    attestations.add_argument("directory", type=Path)
    commands.add_parser("crates").add_argument("directory", type=Path)
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    """Run one command."""
    arguments = parse(argv)
    try:
        match arguments.command:
            case "plan":
                plan()
            case "build":
                build(arguments.identifier)
            case "count":
                count(arguments.version, arguments.artifacts)
            case "count-maven":
                count_maven(arguments.registry, arguments.version, arguments.repository)
            case "attestations":
                verify_attestations(arguments.version, arguments.commit, arguments.directory)
            case "crates":
                print(unpack_crates(arguments.directory))
            case "swift":
                use_local_swift_package(platforms.ROOT)
            case "report":
                report()
    except (RehearsalError, github.GitHubError, tier_versions.TierError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
