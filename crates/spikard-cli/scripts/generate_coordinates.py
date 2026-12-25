#!/usr/bin/env python3
"""Generate the package coordinates table of the CLI from alef.toml.

The published package names come from `[crates.e2e.registry.packages]`, the names the published-package
test apps install. The package manager, and the name of a target without a registry entry, come from
`[crates.readme.languages]`, which also feeds the package READMEs, and so does the support tier. `spikard-cli` is published without
alef.toml, so the generated table is committed; `src/coordinates/mod.rs` tests that it is current.

Usage:
    python3 crates/spikard-cli/scripts/generate_coordinates.py [--check]
"""

import argparse
import sys
import tomllib
from pathlib import Path

CRATE_DIR = Path(__file__).resolve().parent.parent
ALEF_TOML = CRATE_DIR.parent.parent / "alef.toml"
TABLE = CRATE_DIR / "src" / "coordinates" / "table.rs"
RELEASE_DOWNLOAD = "{repository}/releases/download/v{version}"


CORE = "rust"
# ~keep Every language of the table, with the name for people, which alef.toml does not state.
DISPLAY_NAMES = {
    "rust": "Rust",
    "python": "Python",
    "typescript": "TypeScript",
    "ruby": "Ruby",
    "php": "PHP",
    "elixir": "Elixir",
    "go": "Go",
    "java": "Java",
    "kotlin": "Kotlin",
    "csharp": "C#",
    "ffi": "C FFI",
    "swift": "Swift",
    "dart": "Dart",
    "zig": "Zig",
    "wasm": "WebAssembly",
}
# ~keep The Android package has its own README, but it is a second package of the Kotlin binding.
SECOND_PACKAGES = {"kotlin_android"}
# ~keep The `tier` of alef.toml -> the variant of SupportTier. ADR 0026 assigns the tiers.
SUPPORT_TIERS = {1: "Stable", 2: "Preview", 3: "Experimental"}

# ~keep alef calls the TypeScript binding "node" outside the README configuration.
REGISTRY_KEYS = {"typescript": "node"}

# ~keep Package manager in alef.toml -> registry name, install instruction with {package}, {repository}, {version}.
PACKAGE_MANAGERS = {
    "cargo": ("crates.io", "cargo add {package}"),
    "pip": ("PyPI", "pip install {package}"),
    "pnpm": ("npm", "pnpm add {package}"),
    "rubygems": ("RubyGems", "gem install {package}"),
    "composer": ("Packagist", "composer require {package}"),
    "mix": ("Hex", 'add {:{package}, "~> {version}"} to deps in mix.exs, then run mix deps.get'),
    "go get": ("Go modules", "go get {package}"),
    "maven": ("Maven Central", 'add implementation("{package}:{version}") to the Gradle dependencies'),
    "gradle": ("Maven Central", 'add implementation("{package}:{version}") to the Gradle dependencies'),
    "nuget": ("NuGet", "dotnet add package {package}"),
    "pub": ("pub.dev", "dart pub add {package}"),
    "spm": ("Swift Package Manager", "swift package add-dependency {repository} --from {version}"),
    "zig": (
        "GitHub Releases",
        "zig fetch --save " + RELEASE_DOWNLOAD + "/spikard-zig-v{version}.tar.gz",
    ),
}

# ~keep The C library is distributed as release archives, not with a package manager.
OVERRIDES = {
    "ffi": (
        "GitHub Releases",
        "download spikard-c-ffi-{version}-<platform>.tar.gz from " + RELEASE_DOWNLOAD,
    ),
}


def support_tier(alef_crate: dict, language: str) -> str | None:
    """Return the SupportTier variant of a binding, or None for the Rust crate, which has no tier."""
    if language == CORE:
        return None
    tier = alef_crate["readme"]["languages"][language].get("tier")
    if tier not in SUPPORT_TIERS:
        raise SystemExit(f"alef.toml has no tier 1, 2 or 3 for {language}, but {tier}")
    return SUPPORT_TIERS[tier]


def coordinate(alef_crate: dict, language: str) -> dict[str, str | None]:
    """Return the table entry of one language."""
    readme = alef_crate["readme"]["languages"][language]
    registry_entry = alef_crate["e2e"]["registry"]["packages"].get(REGISTRY_KEYS.get(language, language), {})
    package = registry_entry.get("name", readme["package_name"])
    registry, install = OVERRIDES.get(language) or PACKAGE_MANAGERS[readme["package_manager"][0]]
    if registry == "Maven Central" and ":" not in package:
        package = f"{alef_crate[language]['package']}:{package}"
    repository = alef_crate["scaffold"]["repository"]
    # ~keep `{version}` stays: the CLI fills in its own version.
    install = install.replace("{package}", package).replace("{repository}", repository)
    return {
        "id": language,
        "name": DISPLAY_NAMES[language],
        "registry": registry,
        "package": package,
        "install": install,
        "tier": support_tier(alef_crate, language),
    }


def rust_string(value: str) -> str:
    """Return `value` as a Rust string literal."""
    if '"' in value:
        return f'r#"{value}"#'
    return f'"{value}"'


def render(alef_crate: dict) -> str:
    """Return the source of the generated table."""
    languages = set(alef_crate["readme"]["languages"]) - SECOND_PACKAGES
    if languages != set(DISPLAY_NAMES):
        difference = ", ".join(sorted(languages ^ set(DISPLAY_NAMES)))
        raise SystemExit(f"DISPLAY_NAMES in {Path(__file__).name} and alef.toml disagree on: {difference}")

    lines = [
        "// Generated from alef.toml by crates/spikard-cli/scripts/generate_coordinates.py; do not edit.",
        "",
        "use super::{PackageCoordinate, SupportTier};",
        "",
    ]
    for language in DISPLAY_NAMES:
        entry = coordinate(alef_crate, language)
        tier = f"Some(SupportTier::{entry['tier']})" if entry["tier"] else "None"
        doc = "The Rust crate." if language == CORE else f"The {entry['name']} binding."
        lines += [
            f"/// {doc}",
            f"pub const {language.upper()}: PackageCoordinate = PackageCoordinate {{",
            *(f"    {key}: {rust_string(entry[key])}," for key in ("id", "name", "registry", "package", "install")),
            f"    tier: {tier},",
            "};",
            "",
        ]
    order = list(SUPPORT_TIERS.values())
    bindings = sorted(
        (language for language in DISPLAY_NAMES if language != CORE),
        key=lambda language: order.index(support_tier(alef_crate, language)),
    )
    lines += [
        "/// Every language binding, ordered by tier.",
        "#[rustfmt::skip]",
        f"pub const BINDINGS: [PackageCoordinate; {len(bindings)}] = [",
        *(f"    {binding.upper()}," for binding in bindings),
        "];",
        "",
    ]
    return "\n".join(lines)


def main() -> int:
    """Write the table, or compare it with the committed one."""
    parser = argparse.ArgumentParser(description="Generate the package coordinates table of the CLI from alef.toml.")
    parser.add_argument("--check", action="store_true", help="fail if the committed table is stale; write nothing")
    arguments = parser.parse_args()

    with ALEF_TOML.open("rb") as source:
        table = render(tomllib.load(source)["crates"][0])
    if not arguments.check:
        TABLE.write_text(table, encoding="utf-8")
        return 0
    if TABLE.read_text(encoding="utf-8") != table:
        sys.stderr.write(f"{TABLE} is stale; run python3 {Path(__file__).relative_to(ALEF_TOML.parent)}\n")
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
