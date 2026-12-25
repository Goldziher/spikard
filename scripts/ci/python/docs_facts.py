"""Read the version, coordinates, tiers and runtime versions that the docs state, and put them into the text.

No page types one of these values. It names a variable instead, and the docs build replaces it:

    {{ version }}           the workspace version in Cargo.toml
    {{ version_minor }}     its first two numbers
    {{ package.<name> }}    the package coordinate, from the registries in platforms.toml
    {{ runtimes.<name> }}   the language versions supported, from the bindings in platforms.toml
    {{ minimum.<name> }}    the oldest language version, from the manifest that enforces it
    {{ tier.<number> }}     the bindings of a tier, from templates/readme/partials/tier.md.jinja

platforms.toml is the file the release workflow builds and publishes from. `problems` reports each value that a second
file states differently.
"""

from __future__ import annotations

import re
import tomllib
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pathlib import Path

CARGO = "Cargo.toml"
PLATFORMS = "platforms.toml"
ALEF = "alef.toml"
TEMPLATES = "templates/readme"
README = "README.md"
README_TEMPLATE = f"{TEMPLATES}/root.md"
TIERS = f"{TEMPLATES}/partials/tier.md.jinja"
FACTS_PARTIAL = f"{TEMPLATES}/partials/facts.md.jinja"
SNIPPETS = "docs/snippets"

VARIABLE_RE = re.compile(r"(?<!\$)\{\{\s*([\w.]+)\s*\}\}")
UNRESOLVED_RE = re.compile(r"(?<!\$)\{\{.*?\}\}|\{%.*?%\}")
INCLUDE_RE = re.compile(r"\{% include '([^']+)' %\}")
SNIPPET_RE = re.compile(r"""\{\{\s*'([\w/-]+\.md)'\s*\|\s*include_snippet\('(\w+)'\)\s*\}\}""")

# Variable name of each registry entry, and of one package where a registry has several. ~keep
PACKAGES = {
    "python": ("pypi", None),
    "node": ("npm", None),
    "wasm": ("npm-wasm", None),
    "ruby": ("rubygems", None),
    "php": ("packagist", None),
    "rust": ("crates", "spikard"),
    "cli": ("crates", "spikard-cli"),
    "c": ("crates", "spikard-ffi"),
    "elixir": ("hex", None),
    "go": ("go", None),
    "java": ("maven-java", None),
    "kotlin": ("maven-kotlin", None),
    "kotlin_android": ("maven-android", None),
    "csharp": ("nuget", None),
    "dart": ("pub", None),
}
MINIMUMS = {
    "python": ("packages/python/pyproject.toml", r'^requires-python = ">=\s*([\d.]+)"'),
    "node": ("crates/spikard-node/package.json", r'"node": ">=\s*([\d.]+)"'),
    "ruby": ("packages/ruby/spikard.gemspec", r'required_ruby_version = ">=\s*([\d.]+)"'),
    "php": ("packages/php/composer.json", r'"php": ">=\s*([\d.]+)"'),
    "elixir": ("packages/elixir/mix.exs", r'\belixir: "~>\s*([\d.]+)"'),
    "go": ("packages/go/go.mod", r"^go ([\d.]+)$"),
    "java": ("packages/java/pom.xml", r"<maven\.compiler\.release>([\d.]+)<"),
    "csharp": ("packages/csharp/Spikard/Spikard.csproj", r"<TargetFramework>net([\d.]+)<"),
    "kotlin": ("packages/kotlin/build.gradle.kts", r'kotlin\("jvm"\) version "(\d+\.\d+)'),
    "kotlin_jvm": ("packages/kotlin/build.gradle.kts", r"jvmTarget\.set\(JvmTarget\.JVM_(\d+)\)"),
    "dart": ("packages/dart/pubspec.yaml", r'^\s+sdk: ">=\s*([\d.]+)'),
    "swift": ("Package.swift", r"^// swift-tools-version:\s*([\d.]+)"),
    "macos": ("Package.swift", r"\.macOS\(\.v(\d+)"),
    "zig": ("packages/zig/build.zig.zon", r'\.minimum_zig_version = "([\d.]+)"'),
    "wasm": ("crates/spikard-wasm/package.json", r'"node": ">=\s*([\d.]+)"'),
    "rust": (CARGO, r'^rust-version = "([\d.]+)"'),
}
# What the pages call the languages of the tier partial. ~keep
LABELS = {
    "python": "Python",
    "typescript": "TypeScript/Node",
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
    "kotlin_android": "Kotlin-Android",
}
# Where alef.toml and platforms.toml name a language differently from the variables. ~keep
README_LANGUAGES = {"typescript": "node", "ffi": "c"}
TIER_BINDINGS = {"typescript": "node", "ffi": "c-ffi"}
TIER_RE = re.compile(
    r"\{% (?:el)?if language (?:in \[(?P<many>[^\]]*)\]|== \"(?P<one>\w+)\") %\}\s*>\s*> \*\*Binding tier (?P<tier>\d)"
)


class FactError(Exception):
    """A source of a fact is missing or does not hold it."""


def read(root: Path, name: str) -> str:
    """Read one source file."""
    try:
        return (root / name).read_text(encoding="utf-8")
    except FileNotFoundError as error:
        raise FactError(f"{name} is missing; the docs take their facts from it") from error


def shorten(version: str) -> str:
    """Drop a patch number of zero: 3.3.0 is 3.3."""
    return version.removesuffix(".0") if version.count(".") > 1 else version


def language_tiers(root: Path) -> dict[str, int]:
    """The tier of each language that the README notice names."""
    tiers: dict[str, int] = {}
    for match in TIER_RE.finditer(read(root, TIERS)):
        names = re.findall(r'"(\w+)"', match["many"]) if match["many"] else [match["one"]]
        tiers |= dict.fromkeys(names, int(match["tier"]))
    if not tiers:
        raise FactError(f"{TIERS} names no tier")
    return tiers


def load(root: Path) -> dict[str, str]:
    """Return the value of every variable."""
    version = tomllib.loads(read(root, CARGO))["workspace"]["package"]["version"]
    facts = {"version": version, "version_minor": ".".join(version.partition("-")[0].split(".")[:2])}
    platforms = tomllib.loads(read(root, PLATFORMS))
    for name, (registry, package) in PACKAGES.items():
        packages = platforms["registries"].get(registry, {}).get("packages", [])
        if package is None and len(packages) == 1:
            facts[f"package.{name}"] = packages[0]
        elif package in packages:
            facts[f"package.{name}"] = package
        else:
            raise FactError(f"{PLATFORMS}: registry {registry} does not hold the one package of {name}")
    for name, binding in platforms["bindings"].items():
        if binding["runtimes"]:
            facts[f"runtimes.{name}"] = ", ".join(binding["runtimes"])
    for name, (manifest, pattern) in MINIMUMS.items():
        found = re.search(pattern, read(root, manifest), re.MULTILINE)
        if not found:
            raise FactError(f"{manifest} states no minimum version for {name}")
        facts[f"minimum.{name}"] = shorten(found[1])
    tiers = language_tiers(root)
    for tier in sorted(set(tiers.values())):
        facts[f"tier.{tier}"] = ", ".join(LABELS[name] for name, value in tiers.items() if value == tier)
    return facts


def problems(root: Path, facts: dict[str, str]) -> tuple[int, list[str]]:
    """Compare the facts with the other files that state them. Returns the number compared and the differences."""
    compared, found = 0, []
    platforms = tomllib.loads(read(root, PLATFORMS))
    bindings = platforms["bindings"]
    for name, binding in bindings.items():
        minimum = facts.get(f"minimum.{name}")
        if minimum is not None and binding["runtimes"]:
            compared += 1
            if binding["runtimes"][0] != minimum:
                manifest = MINIMUMS[name][0]
                found.append(f"{PLATFORMS}: {name} starts at {binding['runtimes'][0]}, but {manifest} says {minimum}")
    for language, tier in language_tiers(root).items():
        binding = bindings.get(TIER_BINDINGS.get(language, language), platforms["languages"].get(language))
        if binding is not None:
            compared += 1
            if binding["tier"] != tier:
                found.append(f"{TIERS}: {language} is tier {tier}, but {PLATFORMS} says {binding['tier']}")
    for crate in tomllib.loads(read(root, ALEF)).get("crates", []):
        for language, entry in crate.get("readme", {}).get("languages", {}).items():
            package = facts.get(f"package.{README_LANGUAGES.get(language, language)}")
            if package is not None:
                compared += 1
                if entry["package_name"] != package:
                    found.append(f"{ALEF}: the {language} README names {entry['package_name']}, not {package}")
    return compared, found


def render(text: str, facts: dict[str, str]) -> tuple[str, list[str]]:
    """Replace the variables of a page. Returns the text and every expression that is not a known variable."""
    rendered = VARIABLE_RE.sub(lambda match: facts.get(match[1], match[0]), text)
    return rendered, UNRESOLVED_RE.findall(rendered)


def facts_partial(facts: dict[str, str]) -> str:
    """The Jinja partial that gives the minimum versions to the README templates alef renders."""
    minimum = {name.partition(".")[2]: value for name, value in facts.items() if name.startswith("minimum.")}
    entries = ",\n".join(f'  "{key}": "{value}"' for key, value in minimum.items())
    return (
        "{# Generated by `mise run docs:render` from the package manifests. DO NOT EDIT. #}\n"
        f"{{% set minimum = {{\n{entries}\n}} %}}\n"
    )


def render_readme(root: Path, facts: dict[str, str]) -> tuple[str, list[str]]:
    """Render the root README. Returns the text and every expression left in it."""

    def snippet(match: re.Match[str]) -> str:
        path = root / SNIPPETS / match[2] / match[1]
        return path.read_text(encoding="utf-8").rstrip("\n") if path.is_file() else match[0]

    text = read(root, README_TEMPLATE)
    text = INCLUDE_RE.sub(lambda match: read(root, f"{TEMPLATES}/{match[1]}").rstrip("\n"), text)
    return render(SNIPPET_RE.sub(snippet, text), facts)
