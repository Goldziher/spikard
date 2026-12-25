"""Read platforms.toml and derive what a release must contain.

The tier of a binding comes from alef.toml, so that a promotion is an edit in one place.

Every release script reads the file through this module, so the build check, the registry check and the docs page
cannot disagree about which artifacts exist.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[3]
DOCS_PAGE = "docs/reference/platform-support.md"
TIER_1 = 1
STAGES = ("registry", "release-assets", "release")
TIERS = (TIER_1, 2, 3)
TIER_TABLE = "alef.toml"
# The keys of `bindings` that differ from the languages of alef.toml. ~keep
LANGUAGE_KEYS = {"node": "typescript", "c-ffi": "ffi"}
PREVIEW_MINORS = 100
PRERELEASE_LETTERS = {"alpha": "a", "beta": "b", "rc": "rc"}
VERSION = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-(?:alpha|beta|rc)\.(0|[1-9]\d*))?")


class PlatformError(ValueError):
    """platforms.toml contradicts itself."""


class Target(NamedTuple):
    """One Rust target triple."""

    triple: str
    label: str
    required: bool
    primary: bool
    names: dict[str, str]


class Binding(NamedTuple):
    """One package family and the targets it is built for."""

    key: str
    label: str
    tier: int
    build_job: str
    targets: tuple[Target, ...]
    settings: dict


class Registry(NamedTuple):
    """One place a release is published to."""

    key: str
    kind: str
    stage: str
    packages: tuple[str, ...]
    binding: str | None
    assets: tuple[str, ...]
    test_job: str | None
    preview: tuple[str, ...] = ()

    def version_of(self, package: str, version: str) -> str:
        """The version of a package in the release of a workspace version."""
        return preview_version(version) if package in self.preview else version


class Matrix(NamedTuple):
    """The parsed file."""

    targets: dict[str, Target]
    bindings: dict[str, Binding]
    registries: dict[str, Registry]


def language_tiers(root: Path = ROOT) -> dict[str, int]:
    """The `tier` of each language under `[crates.readme.languages]` in alef.toml that has one."""
    crates = tomllib.loads((root / TIER_TABLE).read_text(encoding="utf-8")).get("crates", [])
    return {
        language: entry["tier"]
        # `[[crates]]` is an array of tables in alef.toml. ~keep
        for crate in (crates if isinstance(crates, list) else [crates])
        for language, entry in crate.get("readme", {}).get("languages", {}).items()
        if "tier" in entry
    }


def binding_tier(key: str, settings: dict, languages: dict[str, int]) -> int:
    """The tier of a binding: the one of its language, or its own for a package that is no language binding."""
    language = LANGUAGE_KEYS.get(key, key)
    if "tier" in settings and language in languages:
        raise PlatformError(f"{key} has a tier in platforms.toml; {TIER_TABLE} is the only place for it")
    tier = settings.get("tier", languages.get(language))
    if tier not in TIERS:
        raise PlatformError(f"{TIER_TABLE} has no tier 1, 2 or 3 for {language}")
    return tier


def binding_targets(key: str, tier: int, settings: dict, targets: dict[str, Target]) -> tuple[Target, ...]:
    """The targets a binding is built for: its tier's default set, plus `extra`, minus `unsupported`."""
    tier_1 = tier == TIER_1
    extra, unsupported = settings.get("extra", []), settings.get("unsupported", {})
    unknown = sorted({*extra, *unsupported} - targets.keys())
    if unknown:
        raise PlatformError(f"{key} names unknown targets: {', '.join(unknown)}")
    if tier_1 and unsupported:
        raise PlatformError(f"{key} is Tier 1 and must build every required target; it lists some as unsupported")
    default = {triple for triple, target in targets.items() if (target.required if tier_1 else target.primary)}
    pointless = sorted((set(extra) & default) | (unsupported.keys() - default))
    if pointless:
        raise PlatformError(f"{key} lists targets in extra or unsupported that change nothing: {', '.join(pointless)}")
    chosen = (default | set(extra)) - unsupported.keys()
    return tuple(target for triple, target in targets.items() if triple in chosen)


def load(root: Path = ROOT) -> Matrix:
    """Parse and validate the file."""
    data = tomllib.loads((root / "platforms.toml").read_text(encoding="utf-8"))
    targets = {}
    for triple, entry in data["targets"].items():
        if entry["support"] not in {"required", "best-effort"}:
            raise PlatformError(f"{triple} has an unknown support level: {entry['support']}")
        required = entry["support"] == "required"
        targets[triple] = Target(triple, entry["label"], required, entry["primary"], entry["names"])
    languages = language_tiers(root)
    bindings = {}
    for key, entry in data["bindings"].items():
        tier = binding_tier(key, entry, languages)
        chosen = binding_targets(key, tier, entry, targets)
        bindings[key] = Binding(key, entry["label"], tier, entry["build_job"], chosen, entry)
    registries = {}
    for key, entry in data["registries"].items():
        binding = entry.get("binding")
        if binding is not None and binding not in bindings:
            raise PlatformError(f"registry {key} names an unknown binding: {binding}")
        if entry["stage"] not in STAGES:
            raise PlatformError(f"registry {key} has an unknown stage: {entry['stage']}")
        if unknown := sorted(set(entry.get("preview", [])) - set(entry["packages"])):
            raise PlatformError(f"registry {key} has preview packages it does not publish: {', '.join(unknown)}")
        registries[key] = Registry(
            key,
            entry["kind"],
            entry["stage"],
            tuple(entry["packages"]),
            binding,
            tuple(entry.get("assets", [])),
            entry.get("test_job"),
            tuple(entry.get("preview", [])),
        )
    if not (targets and bindings and registries):
        raise PlatformError("platforms.toml lists no targets, bindings or registries")
    return Matrix(targets, bindings, registries)


def split_prerelease(version: str) -> tuple[str, str, str]:
    """Split 1.2.3-rc.4 into the release, the label and the number."""
    release, _, prerelease = version.partition("-")
    label, _, number = prerelease.partition(".")
    return release, label, number


def preview_version(version: str) -> str:
    """The version of a preview crate, which stays below 1.0: 0.18.0 is 0.18.0, and 1.2.3 is 0.102.3.

    The number grows with every release, and a new minor release is a breaking one for Cargo, which a preview may be.
    """
    match = VERSION.fullmatch(version)
    if not match:
        raise PlatformError(f"the version must look like 1.2.3 or 1.2.3-rc.4, not {version}")
    major, minor = int(match[1]), int(match[2])
    if not major:
        return version
    if minor >= PREVIEW_MINORS:
        raise PlatformError(f"{version} has no preview version: the minor number must be below {PREVIEW_MINORS}")
    return f"0.{major * PREVIEW_MINORS + minor}.{match[3]}{match[4] or ''}"


def pypi_version(version: str) -> str:
    """The PEP 440 form: 1.2.3-rc.4 is 1.2.3rc4."""
    release, label, number = split_prerelease(version)
    return f"{release}{PRERELEASE_LETTERS[label]}{number}" if label else release


def gem_version(version: str) -> str:
    """The RubyGems form: 1.2.3-rc.4 is 1.2.3.pre.rc.4."""
    return version.replace("-", ".pre.", 1)


def expand_assets(binding: Binding, version: str) -> list[str]:
    """The GitHub release files of one binding, one per template, target and artifact runtime."""
    runtimes = binding.settings.get("artifact_runtimes", [""])
    names = []
    for template in binding.settings.get("assets", []):
        for target in binding.targets:
            windows = "windows" in target.triple
            values = {
                **target.names,
                "archive": "zip" if windows else "tar.gz",
                "library": "dll" if windows else "so",
                "prefix": "" if windows else "lib",
                "triple": target.triple,
                "version": version,
            }
            names += [template.format(runtime=runtime, **values) for runtime in runtimes]
    return list(dict.fromkeys(names))


def docs_page(matrix: Matrix) -> str:
    """The support page, rendered from the file."""
    bindings = list(matrix.bindings.values())
    lines = [
        "# Platform support",
        "",
        "<!-- Generated from platforms.toml by scripts/ci/release/check_platforms.py --write-docs. DO NOT EDIT. -->",
        "",
        "This page lists the platforms each release has prebuilt packages for. A release fails when one of them is",
        "missing. On any other platform, build from source.",
        "",
        "## Prebuilt packages",
        "",
        "| Platform | " + " | ".join(binding.label for binding in bindings) + " |",
        "| --- |" + " :---: |" * len(bindings),
    ]
    for target in matrix.targets.values():
        cells = ("yes" if target in binding.targets else "-" for binding in bindings)
        suffix = "" if target.required else ", best effort"
        lines.append(f"| {target.label}{suffix} | " + " | ".join(cells) + " |")
    floors: dict[str, list[str]] = {}
    for binding in bindings:
        floors.setdefault(binding.settings["glibc"], []).append(binding.label)
    lines += ["", "## Oldest glibc", "", "| glibc | Linux glibc packages that need it |", "| --- | --- |"]
    lines += [f"| {floor} | {', '.join(floors[floor])} |" for floor in sorted(floors)]
    lines += ["", "## Language versions", "", "| Binding | Tier | Versions |", "| --- | --- | --- |"]
    lines += [
        f"| {binding.label} | {binding.tier} | {', '.join(binding.settings['runtimes'])} |"
        for binding in bindings
        if binding.settings["runtimes"]
    ]
    notes = [f"- **{binding.label}**: {binding.settings['note']}" for binding in bindings if "note" in binding.settings]
    notes += [
        f"- **{binding.label}** has no {matrix.targets[triple].label} package: {reason}."
        for binding in bindings
        for triple, reason in binding.settings.get("unsupported", {}).items()
    ]
    if notes:
        lines += ["", "## Notes", "", *notes]
    return "\n".join(lines) + "\n"
