"""Install one published package into its test app, print the version it got and run the app's suite.

usage: published_suite.py APP VERSION

VERSION is the workspace version of the release. The package may carry another one: see tier_versions.py. The script
pins that version in test_apps/APP, installs from the registry and reads the version back from what the package
manager installed, never from the manifest it has just written. It then runs the suite and prints how many tests it
collected. It fails on another version, on a failing step and when no test ran.

Each suite has a kind (ADR 0034). A `real-binding` suite starts the server of the installed package. A `contract`
suite sends its requests to the Rust mock server, so its pass does not show that the package serves HTTP. The Rust
suite calls the crate in the test process.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING

import pin_test_app
import platforms
import tier_versions

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "python"))

import package_tests  # noqa: E402
from package_tests import CountError, Counts, Suite  # noqa: E402

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = platforms.ROOT
REAL = "real-binding"
CONTRACT = "contract"
IN_PROCESS = "in-process"
GO_MODULE = "github.com/Goldziher/spikard/packages/go"
MOCK_SERVER = "mock-server.exe" if os.name == "nt" else "mock-server"
MOCK_SERVER_CRATE = "e2e/rust"
# The PHP, WebAssembly and Zig apps start the mock server from here. ~keep
MOCK_SERVER_COPY = "test_apps/rust/target/release"


class PublishedError(RuntimeError):
    """The package cannot be installed, or another one was."""


def capture(command: list[str], directory: Path) -> str:
    """Run a command that prints a version and return what it prints."""
    program = command[0] if "/" in command[0] else shutil.which(command[0])
    if program is None:
        raise PublishedError(f"{command[0]} is not installed")
    result = subprocess.run(
        [program, *command[1:]], cwd=directory, stdout=subprocess.PIPE, encoding="utf-8", errors="replace", check=False
    )
    if result.returncode:
        raise PublishedError(f"{' '.join(command)} failed with exit code {result.returncode}:\n{result.stdout}")
    return package_tests.ANSI.sub("", result.stdout)


def one_match(pattern: str, text: str, where: str) -> str:
    """The version in a text that must name exactly one."""
    found = set(re.findall(pattern, text, flags=re.MULTILINE))
    if len(found) != 1:
        raise PublishedError(f"{where} must name one installed version, found {sorted(found)}")
    return found.pop()


def from_command(pattern: str, *command: str) -> Callable[[Path], str]:
    """Read the installed version from the output of a command."""
    return lambda app: one_match(pattern, capture(list(command), app), " ".join(command))


def from_file(pattern: str, name: str) -> Callable[[Path], str]:
    """Read the installed version from a file that the package manager wrote."""
    return lambda app: one_match(pattern, (app / name).read_text(encoding="utf-8"), name)


def from_npm(package: str) -> Callable[[Path], str]:
    """Read the installed version from the manifest inside node_modules."""
    return lambda app: json.loads((app / "node_modules" / package / "package.json").read_text(encoding="utf-8"))[
        "version"
    ]


def from_cargo_lock(app: Path) -> str:
    """Read the version Cargo resolved, which must come from crates.io."""
    packages = tomllib.loads((app / "Cargo.lock").read_text(encoding="utf-8"))["package"]
    found = [entry for entry in packages if entry["name"] == "spikard"]
    if len(found) != 1 or not found[0].get("source", "").startswith("registry+"):
        raise PublishedError(f"Cargo.lock must name one spikard crate from a registry, found {found}")
    return found[0]["version"]


def from_nuget_assets(app: Path) -> str:
    """Read the version NuGet restored."""
    libraries = json.loads((app / "obj/project.assets.json").read_text(encoding="utf-8"))["libraries"]
    names = [name for name, entry in libraries.items() if entry["type"] == "package"]
    return one_match(r"^Spikard/(\S+)$", "\n".join(names), "obj/project.assets.json")


def from_swift_checkout(app: Path) -> str:
    """Read which release the resolved package downloads. Package.resolved only repeats the branch of the manifest."""
    manifest = (app / ".build/checkouts/spikard/Package.swift").read_text(encoding="utf-8")
    return one_match(r'/releases/download/v([^/"]+)/[^/"]+\.artifactbundle\.zip"', manifest, "the resolved package")


def matches(pattern: str, output: str) -> list[tuple[int, ...]]:
    """The numbers in every test summary of a runner."""
    found = [
        tuple(int(value or 0) for value in match.groups()) for match in re.finditer(pattern, output, flags=re.MULTILINE)
    ]
    if not found:
        raise CountError("the runner printed no test summary, so it ran no test")
    return found


def read_cargo(_reports: Path, output: str) -> Counts:
    """Add up the summary of every test binary."""
    pattern = r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored"
    passed, failed, ignored = (sum(column) for column in zip(*matches(pattern, output), strict=True))
    return Counts(passed + failed + ignored, ignored)


def read_xctest(_reports: Path, output: str) -> Counts:
    """Read the summary of the outermost suite of `swift test`, which is the largest."""
    return Counts(*max(matches(r"Executed (\d+) tests?, with (?:(\d+) tests? skipped and )?", output)))


def read_zig(_reports: Path, output: str) -> Counts:
    """Read the summary of `zig build test --summary all`."""
    return Counts(*matches(r"^Build Summary: .*?\d+/(\d+) tests passed(?: \((\d+) skipped)?", output)[-1])


def read_dart(reports: Path, _output: str) -> Counts:
    """Count the finished tests in the report of `dart test --file-reporter json:`."""
    lines = package_tests.one_file(reports, "*.json").read_text(encoding="utf-8").splitlines()
    events = [json.loads(line) for line in lines if line.startswith("{")]
    done = [event for event in events if event["type"] == "testDone" and not event["hidden"]]
    return Counts(len(done), sum(event["skipped"] for event in done))


@dataclass(frozen=True)
class App:
    """How to install a package into a test app, read back its version and run the suite.

    `language` is the key of tier_versions.py; None is a package that always has the workspace version. `install` and
    `build` run in order around the check of the version. `spelled` turns the version into the form the registry uses.
    `tagged` is set when the app names the release tag, which has the workspace version, and not the package version.
    `sources` are the paths of this checkout that the suite uses in place of a part of the package, because the registry
    does not deliver that part to the app. They must be the ones of the release tag. `not_on` names the values of
    sys.platform on which the generated suite cannot run: there the script installs the package and runs `build` only.
    """

    language: str | None
    package: str
    kind: str
    install: Callable[[str], list[list[str]]]
    installed: Callable[[Path], str]
    command: Callable[[Path], list[str]]
    read: Callable[[Path, str], Counts]
    reports: str | None = None
    mock_server: bool = False
    tagged: bool = False
    spelled: Callable[[str], str] = str
    build: tuple[list[str], ...] = ()
    sources: tuple[str, ...] = ()
    not_on: tuple[str, ...] = ()


def vitest(name: str) -> Callable[[Path], list[str]]:
    """Run the `test` script of an npm app with a JUnit report."""
    return lambda reports: [
        *("pnpm", "run", "test", "--reporter=default", "--reporter=junit"),
        f"--outputFile.junit={reports}/{name}.xml",
    ]


def gradle(package: str, configuration: str) -> Callable[[Path], str]:
    """Ask Gradle which version it resolved. An unresolved one has the suffix ` FAILED`."""
    insight = ("dependencyInsight", "--dependency", package, "--configuration", configuration)
    return from_command(
        rf"^{re.escape(package)}:([^\s:]+)(?: \([^)]*\))?$", "./gradlew", "--quiet", "--console=plain", *insight
    )


# The lockfiles in the repository name another version, so no install may be frozen. ~keep
APPS: dict[str, App] = {
    "python": App(
        "python",
        "spikard",
        REAL,
        lambda _: [["uv", "sync"]],
        from_command(
            r"^installed=(.+)$",
            *("uv", "run", "--no-sync", "python", "-c"),
            "import importlib.metadata as m; print('installed=' + m.version('spikard'))",
        ),
        lambda reports: ["uv", "run", "--no-sync", "pytest", f"--junitxml={reports}/python.xml"],
        package_tests.read_junit,
        spelled=platforms.pypi_version,
    ),
    "node": App(
        "typescript",
        "@spikard/node",
        REAL,
        lambda _: [["pnpm", "install", "--no-frozen-lockfile"]],
        from_npm("@spikard/node"),
        vitest("node"),
        package_tests.read_junit,
    ),
    "wasm": App(
        "wasm",
        "@spikard/node-wasm",
        CONTRACT,
        lambda _: [["pnpm", "install", "--no-frozen-lockfile"]],
        from_npm("@spikard/node-wasm"),
        vitest("wasm"),
        package_tests.read_junit,
        mock_server=True,
    ),
    "ruby": App(
        "ruby",
        "spikard",
        REAL,
        lambda _: [["bundle", "install"]],
        from_command(
            r"^installed=(.+)$",
            *("bundle", "exec", "ruby", "-e"),
            "puts \"installed=#{Gem.loaded_specs.fetch('spikard').version}\"",
        ),
        lambda reports: [
            *("bundle", "exec", "rspec", "--format", "progress"),
            *("--format", "json", "--out", f"{reports}/rspec.json"),
        ],
        package_tests.read_rspec,
        spelled=platforms.gem_version,
    ),
    "php": App(
        "php",
        "goldziher/spikard",
        CONTRACT,
        # ~keep composer.lock holds PHPUnit 13, which PHP 8.3 cannot run.
        lambda version: [["bash", "install.sh", version], ["composer", "update", "--no-interaction"]],
        from_command(
            r"^installed=(.+)$",
            *("php", "-d", "extension=spikard_php", "-r"),
            r'echo "\ninstalled=", phpversion("spikard_php"), "\n";',
        ),
        lambda reports: ["php", "run_tests.php", "--log-junit", f"{reports}/php.xml"],
        package_tests.read_junit,
        mock_server=True,
        # ~keep PIE installs only the extension. The app loads the PHP classes from here.
        sources=("packages/php/src",),
    ),
    "rust": App(
        None,
        "spikard",
        IN_PROCESS,
        lambda _: [["cargo", "update"]],
        from_cargo_lock,
        lambda _: ["cargo", "test", "--no-fail-fast"],
        read_cargo,
    ),
    "elixir": App(
        "elixir",
        "spikard",
        REAL,
        lambda _: [["mix", "deps.get"]],
        from_file(r'^\{<<"version">>,\s*<<"([^"]+)">>\}\.', "deps/spikard/hex_metadata.config"),
        lambda _: ["mix", "test"],
        package_tests.read_exunit,
        # ~keep Compiling the package downloads the library of this platform. mix is a batch file on Windows, which
        # ~keep does not pass parentheses on reliably.
        build=(["mix", "run", "-e", "Spikard.Native.schema_query_only"],),
        # ~keep The suite starts its server through the `elixir` launcher, a batch file on Windows.
        not_on=("win32",),
    ),
    "go": App(
        "go",
        GO_MODULE,
        REAL,
        lambda version: [["go", "get", f"{GO_MODULE}@v{version}"], ["go", "mod", "tidy"]],
        from_command(
            r"^installed=v(\S+)$",
            *("go", "list", "-m", "-f", "installed={{.Version}}{{with .Replace}} replaced by {{.Path}}{{end}}"),
            GO_MODULE,
        ),
        lambda _: ["go", "test", "./...", "-count=1", "-v"],
        package_tests.read_go,
        # ~keep Only the harness imports the module, so cmd/setup writes the linker flags into its package.
        build=(
            ["go", "run", f"{GO_MODULE}/cmd/setup", "-dir", "cmd/harness"],
            ["go", "build", "-o", "cmd/harness/harness", "./cmd/harness/"],
        ),
    ),
    "java": App(
        "java",
        "dev.spikard:spikard",
        REAL,
        lambda _: [],
        from_command(
            r"\bdev\.spikard:spikard:jar:([^\s:]+):",
            *("./mvnw", "-B", "dependency:list", "-DincludeGroupIds=dev.spikard", "-DincludeArtifactIds=spikard"),
        ),
        lambda _: ["./mvnw", "-B", "test"],
        package_tests.read_junit,
        reports="target/surefire-reports",
        mock_server=True,
    ),
    "csharp": App(
        "csharp",
        "Spikard",
        CONTRACT,
        lambda _: [["dotnet", "restore"]],
        from_nuget_assets,
        lambda reports: ["dotnet", "test", "--logger", "trx", "--results-directory", str(reports)],
        package_tests.read_trx,
        mock_server=True,
    ),
    "kotlin": App(
        "kotlin",
        "dev.spikard:spikard-kotlin",
        CONTRACT,
        lambda _: [],
        gradle("dev.spikard:spikard-kotlin", "testRuntimeClasspath"),
        lambda _: ["./gradlew", "test"],
        package_tests.read_junit,
        reports="build/test-results",
        mock_server=True,
    ),
    "kotlin_android": App(
        "kotlin_android",
        "dev.spikard:spikard-android",
        CONTRACT,
        lambda _: [],
        gradle("dev.spikard:spikard-android", "debugUnitTestRuntimeClasspath"),
        lambda _: ["./gradlew", "test"],
        package_tests.read_junit,
        reports="build/test-results",
        mock_server=True,
        # ~keep The AAR holds libraries for Android only. The app builds the one for this machine from here.
        sources=("Cargo.lock", "Cargo.toml", "crates"),
    ),
    "dart": App(
        "dart",
        "spikard",
        REAL,
        lambda _: [["dart", "pub", "get"]],
        from_file(r'^  spikard:\n(?:    .*\n)*?    source: hosted\n    version: "([^"]+)"', "pubspec.lock"),
        lambda reports: ["dart", "test", "--file-reporter", f"json:{reports}/dart.json"],
        read_dart,
    ),
    "swift_e2e": App(
        "swift",
        "Spikard",
        REAL,
        lambda _: [["swift", "package", "resolve"]],
        from_swift_checkout,
        lambda _: ["swift", "test"],
        read_xctest,
    ),
    "zig": App(
        "zig",
        "spikard",
        CONTRACT,
        lambda _: [[sys.executable, str(ROOT / "scripts/ci/zig-inject-dep-hashes.py")]],
        from_file(r'"spikard-(\d+\.\d+\.\d+(?:-[0-9a-z.]+)?)-[0-9A-Za-z_-]{44}"', "build.zig.zon"),
        lambda _: ["zig", "build", "test", "--summary", "all"],
        read_zig,
        mock_server=True,
        tagged=True,
    ),
}


def versions(app: App, workspace: str) -> tuple[str, str]:
    """The version the app must name, and the one the package manager must report."""
    published = tier_versions.published_versions(workspace)[app.language] if app.language else workspace
    return workspace if app.tagged else published, app.spelled(published)


def step(command: list[str], directory: Path, variables: dict[str, str]) -> None:
    """Run one command that must succeed."""
    print(f"$ {' '.join(command)}", flush=True)
    status, _ = package_tests.execute(command, directory, variables)
    if status:
        raise PublishedError(f"{' '.join(command)} failed with exit code {status}")


def require_release_sources(app: App, workspace: str, root: Path, variables: dict[str, str]) -> None:
    """Fail when a path that the suite uses from this checkout differs from the release tag."""
    if not app.sources:
        return
    tag, paths = f"refs/tags/v{workspace}", ", ".join(app.sources)
    step(["git", "fetch", "--quiet", "--no-tags", "--depth=1", "origin", tag], root, variables)
    try:
        step(["git", "diff", "--exit-code", "--stat", "FETCH_HEAD", "--", *app.sources], root, variables)
    except PublishedError as error:
        raise PublishedError(f"{paths} differs from v{workspace}; run this workflow from the release tag") from error
    print(f"{app.package}: the suite uses {paths} of this checkout, which has the contents of v{workspace}")


def build_mock_server(root: Path, variables: dict[str, str]) -> None:
    """Build the mock server from this checkout, so that a contract suite needs no other registry than its own."""
    manifest = f"{MOCK_SERVER_CRATE}/Cargo.toml"
    step(["cargo", "build", "--release", "--manifest-path", manifest, "--bin", "mock-server"], root, variables)
    copy = root / MOCK_SERVER_COPY
    copy.mkdir(parents=True, exist_ok=True)
    shutil.copy2(root / MOCK_SERVER_CRATE / "target/release" / MOCK_SERVER, copy / MOCK_SERVER)


def run(name: str, workspace: str, root: Path = ROOT) -> int:
    """Install the package and run the suite. Returns the status of the runner, or 1 when a check fails."""
    app = APPS[name]
    directory = root / "test_apps" / name
    variables = dict(os.environ)
    wanted, expected = versions(app, workspace)
    require_release_sources(app, workspace, root, variables)
    if name in pin_test_app.PINS and pin_test_app.main([name, wanted, str(root)]):
        return 1
    for command in app.install(wanted):
        step(command, directory, variables)
    installed = app.installed(directory)
    print(f"{name}: installed {app.package} {installed}", flush=True)
    if installed != expected:
        raise PublishedError(f"expected {app.package} {expected}, but {installed} is installed")
    if app.mock_server:
        build_mock_server(root, variables)
    for command in app.build:
        step(command, directory, variables)
    if sys.platform in app.not_on:
        print(f"{name}: loaded {app.package} {installed}. The suite cannot run on {sys.platform}, so no test ran.")
        return 0
    reports = f"test_apps/{name}/{app.reports}" if app.reports else None
    suite = Suite(f"test_apps/{name}", app.command, app.read, reports)
    status, counts = package_tests.run_suite(suite, root, variables)
    print(
        f"{name}: {app.kind} suite: {counts.collected} tests collected, {counts.skipped} skipped, {counts.ran} ran, "
        f"with {app.package} {installed}"
    )
    if app.kind == CONTRACT:
        print("The mock server answered these tests. They do not show that the package serves HTTP.")
    if status:
        raise PublishedError(f"the suite failed with exit code {status}")
    if counts.ran <= 0:
        raise PublishedError("no test ran")
    return 0


def main(argv: list[str]) -> int:
    """Test the package named on the command line."""
    if len(argv) != 2 or argv[0] not in APPS or not platforms.VERSION.fullmatch(argv[1]):
        print(f"::error::expected an app ({', '.join(APPS)}) and a version, got {argv}", file=sys.stderr)
        return 2
    for stream in (sys.stdout, sys.stderr):
        # A Windows runner writes cp1252 to a pipe, which cannot hold the marks that test runners print. ~keep
        stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        return run(*argv)
    except FileNotFoundError as error:
        print(f"::error::{argv[0]}: {error.filename} does not exist", file=sys.stderr)
    except (PublishedError, CountError, OSError, ValueError, KeyError) as error:
        print(f"::error::{argv[0]}: {error}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
