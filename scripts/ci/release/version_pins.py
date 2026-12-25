"""Compare the version pins that `alef sync-versions` does not reach with the version in Cargo.toml.

usage: version_pins.py [--write] [--root repository-root]

Covers the installation instructions in PROSE and the project version in GRADLE. Alef skips the Gradle file because it
looks for it in the Kotlin source directory. `--write` sets every recognised pin; `mise run version:sync` uses it.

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

PROSE = ("docs/getting-started/installation.md", "docs/llms.txt", "README.md", "templates/readme/root.md")
GRADLE = "packages/kotlin/build.gradle.kts"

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
GRADLE_PIN = re.compile(r'^(?P<lead>version = ")(?P<version>[^"]*)(?=")', re.MULTILINE)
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
    total, errors = 0, []
    for name in (*PROSE, GRADLE):
        path, pattern = root / name, GRADLE_PIN if name == GRADLE else PIN
        text = path.read_text(encoding="utf-8")
        if arguments.write:
            updated = pattern.sub(lambda pin: pin["lead"] + wanted(pin["version"], version), text)
            if updated != text:
                path.write_text(updated, encoding="utf-8")
                print(f"updated {name}")
            text = updated
        count, found = check(name, text, pattern, version, [] if name == GRADLE else old)
        total += count
        errors += found
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    print(f"compared {total} version pins in {len(PROSE) + 1} files with {version}, found {len(errors)} errors")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
