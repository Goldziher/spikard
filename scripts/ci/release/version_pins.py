"""Compare the version pins that `alef sync-versions` does not reach with the version in Cargo.toml.

usage: version_pins.py [--write] [--root repository-root]

Covers the rendered README in PROSE, and the build files in BUILD_FILES. Alef skips the Gradle file because it looks for
it in the Kotlin source directory, and it does not write the hand-written POM of the Java examples. `--write` sets every
recognised pin; `mise run version:sync` uses it.

Also covers the preview crates of platforms.toml, which stay below 1.0: the version in the manifest of each, and every
requirement on it in the manifests that match CARGO_MANIFESTS. Alef leaves both alone, because such a crate does not
inherit the workspace version.

Prose fails when a recognised pin has another version, when it names any older release of CHANGELOG.md, or when a file
has no pin at all. A pin with two numbers, such as `~> 1.2`, is compared with the first two numbers of the version.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

import changelog
import platforms

# The docs and the README template name a variable instead of a version; docs_build.py checks them. ~keep
PROSE = ("README.md",)

NUMBER = r"\d+\.\d+(?:\.\d+(?:-(?:alpha|beta|rc)\.?\d+)?)?"
END = r"(?!\.?\d)"
# What stands between the package name and its version in each package manager's syntax. ~keep
SEPARATORS = (
    r"[@-]",
    r"/(?:archive|releases/download)/(?:refs/tags/)?",
    r"""["']?\s*:\s*["']?""",
    r"""["']?,\s*["']""",
    r"""\s*=\s*(?:\{\s*version\s*=\s*)?["']""",
    r"""\.git["'],\s*(?:from|exact):\s*["']""",
    r"</artifactId>\s*<version>",
    r'"\s+Version="',
    r"\s+(?:--version|-v)[ =]",
)
PIN = re.compile(
    rf"(?P<lead>spikard(?:[/-][\w-]+)*(?!\w)(?:{'|'.join(SEPARATORS)})?\s*(?:~>|\^|==|>=)?\s*v?)(?P<version>{NUMBER}){END}",
    re.IGNORECASE,
)
GRADLE = "packages/kotlin/build.gradle.kts"
BUILD_FILES = {
    GRADLE: re.compile(r'^(?P<lead>version = ")(?P<version>[^"]*)(?=")', re.MULTILINE),
    "examples/java/pom.xml": re.compile(r"(?P<lead><spikard\.version>)(?P<version>[^<]*)(?=</spikard\.version>)"),
}
PATTERNS = dict.fromkeys(PROSE, PIN) | BUILD_FILES
CARGO_MANIFESTS = (
    "Cargo.toml",
    "crates/*/Cargo.toml",
    "packages/*/rust/Cargo.toml",
    "packages/elixir/native/*/Cargo.toml",
    "packages/ruby/ext/*/native/Cargo.toml",
)
PACKAGE_VERSION = re.compile(r'^(?P<lead>version = ")(?P<version>[^"]*)(?=")', re.MULTILINE)
RELEASED = re.compile(r"^## \[(\d[^\]]*)\]", re.MULTILINE)


def wanted(pin: str, version: str) -> str:
    """The version a pin must have, with as many numbers as it has now."""
    return version if pin.count(".") > 1 else ".".join(version.split("-", 1)[0].split(".", 2)[:2])


def check(name: str, text: str, pattern: re.Pattern[str], version: str, old: list[str]) -> tuple[int, list[str]]:
    """Count the pins of one file and list what is stale in it."""
    pins = list(pattern.finditer(text))
    if not pins:
        return 0, [f"{name}: found no version pin"]
    errors, reported = [], set()
    for pin in pins:
        if pin["version"] != (expected := wanted(pin["version"], version)):
            reported.add(pin.start("version"))
            line = text.count("\n", 0, pin.start("version")) + 1
            errors.append(f"{name}:{line}: {pin['version']} must be {expected}")
    if old:
        released = "|".join(re.escape(number) for number in sorted(old, key=len, reverse=True))
        for mention in re.finditer(rf"(?<![\d.])(?:{released})(?!\.?\d|-(?:alpha|beta|rc))", text):
            if mention.start() not in reported:
                line = text.count("\n", 0, mention.start()) + 1
                errors.append(f"{name}:{line}: names the older release {mention[0]}; the version is {version}")
    return len(pins), errors


def preview_pins(root: Path) -> list[tuple[str, re.Pattern[str]]]:
    """Every manifest that names the version of a preview crate, with the pattern of the pin."""
    crates = [crate for registry in platforms.load(root).registries.values() for crate in registry.preview]
    manifests = sorted({path for pattern in CARGO_MANIFESTS for path in root.glob(pattern)})
    pins = [(f"crates/{crate}/Cargo.toml", PACKAGE_VERSION) for crate in crates]
    for crate in crates:
        requirement = re.compile(
            rf'^(?P<lead>{re.escape(crate)} = \{{[^}}\n]*\bversion = ")(?P<version>[^"]*)(?=")', re.MULTILINE
        )
        pins += [
            (path.relative_to(root).as_posix(), requirement)
            for path in manifests
            if requirement.search(path.read_text(encoding="utf-8"))
        ]
    return pins


def main(argv: list[str]) -> int:
    """Check every file, after setting the pins with --write."""
    parser = argparse.ArgumentParser(description="Check the version pins that alef does not manage.")
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--root", type=Path, default=platforms.ROOT)
    arguments = parser.parse_args(argv)
    root = arguments.root
    version = changelog.workspace_version(root)
    # Only full numbers: a two-number mention such as `Zig 0.17` can belong to another tool. ~keep
    releases = RELEASED.findall((root / changelog.CHANGELOG).read_text(encoding="utf-8"))
    old = [release for release in releases if release != version]
    preview = platforms.preview_version(version)
    places = [(name, pattern, version) for name, pattern in PATTERNS.items()]
    places += [(name, pattern, preview) for name, pattern in preview_pins(root)]
    total, errors = 0, []
    for name, pattern, expected in places:
        path = root / name
        text = path.read_text(encoding="utf-8")
        if arguments.write:
            updated = pattern.sub(lambda pin, new=expected: pin["lead"] + wanted(pin["version"], new), text)
            if updated != text:
                path.write_text(updated, encoding="utf-8")
                print(f"updated {name}")
            text = updated
        count, found = check(name, text, pattern, expected, old if name in PROSE else [])
        total += count
        errors += found
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    files = len({name for name, *_ in places})
    print(f"compared {total} version pins in {files} files with {version}, found {len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
