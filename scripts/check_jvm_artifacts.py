#!/usr/bin/env python3
"""Check the JVM packages against each other and against the JDK baseline.

Every class of the Java and the Kotlin jar must have the class file version of the baseline and no preview minor
version, and the Kotlin jar must have no class of the Java jar.

The baseline is `maven.compiler.release` in packages/java/pom.xml. The script prints how many classes it examined and
fails when a jar has none.
"""

from __future__ import annotations

import argparse
import re
import struct
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLASS_MAGIC = 0xCAFEBABE
CLASS_HEADER = struct.Struct(">IHH")
# The class file major version of JDK n is n + 44. ~keep
MAJOR_OFFSET = 44


class CheckError(Exception):
    """An artifact or a manifest that cannot be examined."""


def jdk_baseline(root: Path) -> int:
    """Return the JDK release the Java package is compiled for."""
    pom = (root / "packages/java/pom.xml").read_text(encoding="utf-8")
    match = re.search(r"<maven\.compiler\.release>(\d+)</", pom)
    if match is None:
        raise CheckError("packages/java/pom.xml states no maven.compiler.release")
    return int(match.group(1))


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
    """Check the jars and return the exit code."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    parser.add_argument("--java", type=Path, required=True)
    parser.add_argument("--kotlin", type=Path)
    options = parser.parse_args(arguments)

    try:
        problems, count = jar_problems(options.java, options.kotlin, jdk_baseline(options.root))
    except (CheckError, OSError, zipfile.BadZipFile) as error:
        sys.stderr.write(f"error: {error}\n")
        return 1
    for problem in problems:
        sys.stderr.write(f"error: {problem}\n")
    sys.stdout.write(f"{count} classes examined, {len(problems)} problems\n")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
