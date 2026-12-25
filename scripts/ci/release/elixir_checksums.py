"""Name the native archives of the Hex package the way RustlerPrecompiled asks for them, and checksum them.

usage: elixir_checksums.py repack --version 1.2.3 --artifacts DIR
       elixir_checksums.py write --version 1.2.3 --artifacts DIR --output FILE

RustlerPrecompiled requests a Windows library without the `lib` prefix, and loads the file of that name from the
archive. The action that builds the archives always adds the prefix. `repack` renames the archives in DIR and the
library inside each of them.

`write` fails unless DIR holds the archive of every target and NIF version in platforms.toml and each archive holds
exactly the library it is named after. The keys it writes are the file names on the GitHub release, and the checksums
are those of the archives this run built.
"""

from __future__ import annotations

import argparse
import sys
import tarfile
from pathlib import Path

import platforms
from release_manifest import digest

ARCHIVE = ".tar.gz"
PREFIX = "lib"


class ArchiveError(RuntimeError):
    """An archive is missing, or RustlerPrecompiled would not find the library in it."""


def members(path: Path) -> list[str]:
    """The file names in an archive."""
    with tarfile.open(path, "r:gz") as archive:
        return archive.getnames()


def repack(names: list[str], directory: Path) -> int:
    """Rename every archive that has the prefix although platforms.toml names it without; returns how many match."""
    matching = 0
    for name in names:
        target, source = directory / name, directory / f"{PREFIX}{name}"
        if not name.startswith(PREFIX) and source.is_file():
            library, old = name.removesuffix(ARCHIVE), f"{PREFIX}{name}".removesuffix(ARCHIVE)
            with tarfile.open(source, "r:gz") as built, tarfile.open(target, "w:gz") as renamed:
                member = built.getmember(old)
                content = built.extractfile(member)
                member.name = library
                renamed.addfile(member, content)
            source.unlink()
            print(f"renamed {source.name} to {name}")
        matching += target.is_file()
    if not matching:
        raise ArchiveError(f"{directory} holds no archive that platforms.toml names")
    return matching


def checksums(names: list[str], directory: Path) -> dict[str, str]:
    """The checksum of every archive, after a look inside it."""
    missing = [name for name in names if not (directory / name).is_file()]
    if missing or not names:
        raise ArchiveError(f"missing native archives: {', '.join(missing) or 'none is expected'}")
    for name in names:
        if (found := members(directory / name)) != [name.removesuffix(ARCHIVE)]:
            raise ArchiveError(f"{name} must hold only {name.removesuffix(ARCHIVE)}, found {', '.join(found)}")
    return {name: digest(directory / name) for name in names}


def render(entries: dict[str, str]) -> str:
    """The Elixir map that RustlerPrecompiled reads."""
    lines = "".join(f'  "{name}" => "sha256:{value}",\n' for name, value in sorted(entries.items()))
    return f"%{{\n{lines}}}\n"


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description="Prepare the native archives of the Hex package.")
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("repack", "write"):
        command = commands.add_parser(name)
        command.add_argument("--version", required=True)
        command.add_argument("--artifacts", required=True, type=Path)
    commands.choices["write"].add_argument("--output", required=True, type=Path)
    arguments = parser.parse_args(argv)
    names = platforms.expand_assets(platforms.load().bindings["elixir"], arguments.version)
    try:
        if arguments.command == "repack":
            print(f"{repack(names, arguments.artifacts)} archives have the name RustlerPrecompiled asks for")
        else:
            entries = checksums(names, arguments.artifacts)
            arguments.output.write_text(render(entries), encoding="utf-8")
            print(f"wrote {len(entries)} checksums to {arguments.output}")
    except (ArchiveError, KeyError, OSError, tarfile.TarError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
