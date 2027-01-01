"""Read the version, coordinates, tiers and runtime versions that the docs state, and put them into the text.

No page types one of these values. It names a variable instead, and the docs build replaces it:

    {{ version }}           the workspace version in Cargo.toml
    {{ version_minor }}     its first two numbers
    {{ package.<name> }}    the package coordinate, from the registries in platforms.toml
    {{ runtimes.<name> }}   the language versions supported, from the bindings in platforms.toml
    {{ minimum.<name> }}    the oldest version of a language or its host, from the manifest that enforces it
    {{ tier.<number> }}     the bindings of a tier, from the `tier` of each README language in alef.toml
    {{ published.<name> }}  the version a binding publishes, which its tier decides (scripts/ci/release/tier_versions.py)
    {{ requirement.elixir }} the Mix requirement that resolves the published version of the Elixir package

platforms.toml is the file the release workflow builds and publishes from. No manifest of the Elixir package states an
Erlang/OTP version, so `languages.elixir.otp` in platforms.toml does. `problems` reports each value that a second file
states differently.

The code of an example region is published as it is: braces in it are code, not a variable.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

# The rule for the version a binding publishes has one definition, which the release uses. ~keep
sys.path.append(str(Path(__file__).resolve().parents[1] / "release"))

import tier_versions

CARGO = "Cargo.toml"
PLATFORMS = "platforms.toml"
ALEF = "alef.toml"
TEMPLATES = "templates/readme"
README = "README.md"
README_TEMPLATE = f"{TEMPLATES}/root.md"
FACTS_PARTIAL = f"{TEMPLATES}/partials/facts.md.jinja"
SNIPPETS = "docs/snippets"
TIER_VERSIONS = "scripts/ci/release/tier_versions.py"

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
    "ios": ("Package.swift", r"\.iOS\(\.v(\d+)"),
    "zig": ("packages/zig/build.zig.zon", r'\.minimum_zig_version = "([\d.]+)"'),
    "wasm": ("crates/spikard-wasm/package.json", r'"node": ">=\s*([\d.]+)"'),
    "rust": (CARGO, r'^rust-version = "([\d.]+)"'),
}
# Set when the Kotlin package takes its JVM target from the Java package instead of naming one. ~keep
KOTLIN_BASELINE = "JvmTarget.fromTarget(jdkBaseline)"
# What the pages call the README languages of alef.toml, in the order in which they list them. ~keep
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
# The README language of alef.toml that is the core and has no tier. ~keep
CORE_LANGUAGE = "rust"
TAG_VERSIONED_RE = re.compile(r"^TAG_VERSIONED = \(([^)]*)\)", re.MULTILINE)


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


def readme_languages(root: Path) -> dict[str, dict]:
    """The README entry of each language in alef.toml."""
    crates = tomllib.loads(read(root, ALEF)).get("crates", [])
    return {
        language: entry for crate in crates for language, entry in crate.get("readme", {}).get("languages", {}).items()
    }


def language_tiers(root: Path) -> dict[str, int]:
    """The tier of each language binding in alef.toml, which also decides the published version."""
    entries = {language: entry for language, entry in readme_languages(root).items() if language != CORE_LANGUAGE}
    if not entries:
        raise FactError(f"{ALEF} has no README language with a tier")
    if untiered := sorted(language for language, entry in entries.items() if "tier" not in entry):
        raise FactError(f"{ALEF}: no `tier` for {', '.join(untiered)}, which sets the published version")
    tiers = {language: entry["tier"] for language, entry in entries.items()}
    if unknown := sorted(tiers.keys() - LABELS.keys()):
        raise FactError(f"{ALEF} has a tier for {', '.join(unknown)}, which the docs have no name for")
    return {language: tiers[language] for language in LABELS if language in tiers}


def tag_versioned(root: Path) -> frozenset[str]:
    """The languages whose registry reads the version from the release tag, so it carries no pre-release marker."""
    found = TAG_VERSIONED_RE.search(read(root, TIER_VERSIONS))
    names = frozenset(re.findall(r'"(\w+)"', found[1])) if found else frozenset()
    if not names or names - LABELS.keys():
        raise FactError(f"{TIER_VERSIONS}: TAG_VERSIONED must name languages of {ALEF}")
    return names


def minimum(root: Path, name: str) -> str:
    """The oldest version that the manifest of one language or host names."""
    manifest, pattern = MINIMUMS[name]
    text = read(root, manifest)
    if name == "kotlin_jvm" and KOTLIN_BASELINE in text:
        return minimum(root, "java")
    found = re.search(pattern, text, re.MULTILINE)
    if not found:
        raise FactError(f"{manifest} states no minimum version for {name}")
    return shorten(found[1])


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
    facts |= {f"minimum.{name}": minimum(root, name) for name in MINIMUMS}
    otp = platforms.get("languages", {}).get("elixir", {}).get("otp")
    if not otp:
        raise FactError(f"{PLATFORMS}: `languages.elixir` states no minimum `otp`")
    facts["minimum.otp"] = otp
    tiers = language_tiers(root)
    for tier in sorted(set(tiers.values())):
        facts[f"tier.{tier}"] = ", ".join(LABELS[name] for name, value in tiers.items() if value == tier)
    return facts | published(root, facts, tiers)


def published(root: Path, facts: dict[str, str], tiers: dict[str, int]) -> dict[str, str]:
    """The version that an install command of each binding names."""
    version = facts["version"]
    tagged = tag_versioned(root)
    try:
        versions = {
            language: version if language in tagged else tier_versions.tier_version(version, tier)
            for language, tier in tiers.items()
        }
    except tier_versions.TierError as error:
        raise FactError(f"{CARGO}: {error}") from error
    found = {f"published.{README_LANGUAGES.get(language, language)}": value for language, value in versions.items()}
    if "elixir" in versions:
        # A requirement on two numbers does not match a pre-release. ~keep
        elixir = versions["elixir"]
        found["requirement.elixir"] = f"~> {elixir if '-' in elixir else facts['version_minor']}"
    return found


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
    for language, entry in readme_languages(root).items():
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


def render_readme(root: Path, facts: dict[str, str], verbatim: frozenset[str]) -> tuple[str, list[str]]:
    """Render the root README. Returns the text and every expression left in it.

    `verbatim` names the snippets that come from a region.
    """
    text = read(root, README_TEMPLATE)
    text = INCLUDE_RE.sub(lambda match: read(root, f"{TEMPLATES}/{match[1]}").rstrip("\n"), text)
    parts: list[str] = []
    left: list[str] = []
    position = 0

    def add(part: str) -> None:
        rendered, unresolved = render(part, facts)
        parts.append(rendered)
        left.extend(unresolved)

    for match in SNIPPET_RE.finditer(text):
        add(text[position : match.start()])
        position = match.end()
        name = f"{SNIPPETS}/{match[2]}/{match[1]}"
        path = root / name
        content = path.read_text(encoding="utf-8").rstrip("\n") if path.is_file() else match[0]
        if name in verbatim:
            parts.append(content)
        else:
            add(content)
    add(text[position:])
    return "".join(parts), left
