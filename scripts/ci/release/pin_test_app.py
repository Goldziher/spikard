"""Make a published-package test app install one exact version.

usage: pin_test_app.py APP VERSION [repository-root]

The apps in test_apps/ are generated and name another version. The script fails unless it finds the expected number of
pins in the app, so a change of the generated file cannot leave the test on an old package. It also exempts that version
from the minimum release age of pnpm in the wasm app: alef exempts the workspace version, and @spikard/node-wasm is
published under another one from 1.0.0 (tier_versions.py). The node app exempts every version.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[3]
VERSION = re.compile(r"\d+\.\d+\.\d+(-(alpha|beta|rc)\.\d+)?")


class Pin(NamedTuple):
    """Where an app names the version: the text before it, the version or range, and how often both occur."""

    file: str
    lead: str
    old: str = r'[^"]+'
    count: int = 1
    prefix: str = ""


PINS = {
    "csharp": Pin("Spikard.E2eTests.csproj", r'<PackageReference Include="Spikard" Version="'),
    "dart": Pin("pubspec.yaml", r"^  spikard: ", r"\S+"),
    "elixir": Pin("mix.exs", r'\{:spikard, "'),
    "java": Pin(
        "pom.xml",
        r"<groupId>dev\.spikard</groupId>\s*<artifactId>spikard</artifactId>\s*<version>",
        r"[^<]+",
    ),
    "kotlin": Pin("build.gradle.kts", r"dev\.spikard:spikard-kotlin:"),
    "kotlin_android": Pin("build.gradle.kts", r"dev\.spikard:spikard-android:", count=2),
    "node": Pin("package.json", r'^    "@spikard/node": "'),
    # ~keep install.sh takes the version as an argument. This script compares it with the one the extension reports.
    "php": Pin("run_tests.php", r"(?:\$loadedVersion !== '|expected version: )", r"\d[0-9A-Za-z.-]*", count=2),
    "python": Pin("pyproject.toml", r'"spikard=='),
    "ruby": Pin("Gemfile", r'^gem "spikard", "'),
    "rust": Pin("Cargo.toml", r'^spikard = (?:\{ version = )?"', prefix="="),
    "swift_e2e": Pin("Package.swift", r'branch: "release/swift/'),
    "wasm": Pin("package.json", r'^    "@spikard/node-wasm": "'),
    "zig": Pin("build.zig.zon", r"(?:releases/download/|spikard-zig-)v", r"[^/\"]+?(?=/|\.tar\.gz)", count=2),
}
AGE_EXEMPTIONS = {
    "wasm": Pin("pnpm-workspace.yaml", r'^minimumReleaseAgeExclude:\n  - "@spikard/node-wasm@'),
}


def entries(app: str) -> list[Pin]:
    """Every place where the app names the version."""
    return [PINS[app], *([AGE_EXEMPTIONS[app]] if app in AGE_EXEMPTIONS else [])]


def pin(text: str, app: str, version: str, entry: Pin | None = None) -> str:
    """The file with the version in place of every pin, which is the package requirement unless an entry is given."""
    entry = entry or PINS[app]
    pattern = re.compile(rf"(?P<lead>{entry.lead}){entry.old}", re.MULTILINE)
    text, found = pattern.subn(lambda match: f"{match['lead']}{entry.prefix}{version}", text)
    if found != entry.count:
        raise ValueError(f"test_apps/{app}/{entry.file} must name the version {entry.count} times, found {found}")
    return text


def main(argv: list[str]) -> int:
    """Rewrite the files of one app."""
    if len(argv) not in (2, 3) or argv[0] not in PINS or not VERSION.fullmatch(argv[1]):
        print(f"::error::expected an app ({', '.join(PINS)}) and a version, got {argv}", file=sys.stderr)
        return 1
    app, version = argv[:2]
    directory = (Path(argv[2]) if len(argv) > 2 else ROOT) / "test_apps" / app
    try:
        texts = {
            entry: pin((directory / entry.file).read_text(encoding="utf-8"), app, version, entry)
            for entry in entries(app)
        }
    except (OSError, ValueError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    for entry, text in texts.items():
        (directory / entry.file).write_text(text, encoding="utf-8")
        print(f"{directory / entry.file} names {version} in {entry.count} places")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
