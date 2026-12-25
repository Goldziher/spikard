#!/usr/bin/env python3
"""Check the JVM packages against each other and against the JDK baseline.

Commands:

  version   the Kotlin and Kotlin-Android builds state the version of the Cargo workspace; `alef validate versions`
            reads no Gradle file
  jars      every class of the Java and the Kotlin jar has the class file version of the baseline and no preview minor
            version, and the Kotlin jar has no class of the Java jar

The baseline is `maven.compiler.release` in packages/java/pom.xml. Every command prints how much it examined and fails
when that is nothing.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLASS_MAGIC = 0xCAFEBABE
CLASS_HEADER = struct.Struct(">IHH")
# The class file major version of JDK n is n + 44. ~keep
MAJOR_OFFSET = 44
GRADLE_BUILDS = ("packages/kotlin/build.gradle.kts", "packages/kotlin-android/build.gradle.kts")
GRADLE_VERSION = re.compile(r'^\s*version = "([^"]+)"', re.MULTILINE)


class CheckError(Exception):
    """An artifact or a manifest that cannot be examined."""


def workspace_version(root: Path) -> str:
    """Return the version of the Cargo workspace."""
    return tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def jdk_baseline(root: Path) -> int:
    """Return the JDK release the Java package is compiled for."""
    pom = (root / "packages/java/pom.xml").read_text(encoding="utf-8")
    match = re.search(r"<maven\.compiler\.release>(\d+)</", pom)
    if match is None:
        raise CheckError("packages/java/pom.xml states no maven.compiler.release")
    return int(match.group(1))


def version_problems(root: Path) -> list[str]:
    """Return one message per Gradle build whose version is not that of the workspace."""
    expected = workspace_version(root)
    problems = []
    for name in GRADLE_BUILDS:
        match = GRADLE_VERSION.search((root / name).read_text(encoding="utf-8"))
        if match is None:
            raise CheckError(f"{name} states no version")
        if match.group(1) != expected:
            problems.append(
                f"{name}: version {match.group(1)}, the workspace is at {expected}; run `mise run alef:sync`"
            )
    return problems


def class_versions(jar: Path) -> dict[str, tuple[int, int]]:
    """Return the major and minor class file version of every class in a jar."""
    versions = {}
    with zipfile.ZipFile(jar) as archive:
        for name in archive.namelist():
            if not name.endswith(".class"):
                continue
            with archive.open(name) as entry:
                header = entry.read(CLASS_HEADER.size)
            if len(header) != CLASS_HEADER.size:
                raise CheckError(f"{jar}: {name} is not a class file")
            magic, minor, major = CLASS_HEADER.unpack(header)
            if magic != CLASS_MAGIC:
                raise CheckError(f"{jar}: {name} is not a class file")
            versions[name] = (major, minor)
    if not versions:
        raise CheckError(f"{jar} holds no class")
    return versions


def jar_problems(java_jar: Path, kotlin_jar: Path | None, baseline: int) -> tuple[list[str], int]:
    """Return the problems of the jars and the number of classes examined."""
    expected = (baseline + MAJOR_OFFSET, 0)
    java = class_versions(java_jar)
    jars = [(java_jar, java)]
    problems = []
    if kotlin_jar is not None:
        kotlin = class_versions(kotlin_jar)
        jars.append((kotlin_jar, kotlin))
        shared = sorted(set(java) & set(kotlin) - {"module-info.class"})
        problems.extend(f"{kotlin_jar}: {name} is also in {java_jar}" for name in shared)
    problems.extend(
        f"{jar}: {name} has class file version {major}.{minor}, expected {expected[0]}.{expected[1]}"
        for jar, versions in jars
        for name, (major, minor) in sorted(versions.items())
        if (major, minor) != expected
    )
    return problems, sum(len(versions) for _, versions in jars)


def main(arguments: list[str] | None = None) -> int:
    """Run one command and return the exit code."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version")
    jars = commands.add_parser("jars")
    jars.add_argument("--java", type=Path, required=True)
    jars.add_argument("--kotlin", type=Path)
    options = parser.parse_args(arguments)

    try:
        if options.command == "version":
            problems = version_problems(options.root)
            examined = f"{len(GRADLE_BUILDS)} Gradle builds"
        else:
            problems, count = jar_problems(options.java, options.kotlin, jdk_baseline(options.root))
            examined = f"{count} classes"
    except (CheckError, OSError, zipfile.BadZipFile) as error:
        sys.stderr.write(f"error: {error}\n")
        return 1
    for problem in problems:
        sys.stderr.write(f"error: {problem}\n")
    sys.stdout.write(f"{examined} examined, {len(problems)} problems\n")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
