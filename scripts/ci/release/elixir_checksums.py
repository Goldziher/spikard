"""Write the checksum file the Hex package uses to verify the native library it downloads.

usage: elixir_checksums.py --version 1.2.3 --artifacts DIR --output FILE

Fails unless DIR holds the archive of every target and NIF version in platforms.toml. The keys are the file names on
the GitHub release, and the checksums are those of the archives this run built.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

import platforms
from release_manifest import digest


def render(checksums: dict[str, str]) -> str:
    """The Elixir map that RustlerPrecompiled reads."""
    entries = "".join(f'  "{name}" => "sha256:{value}",\n' for name, value in sorted(checksums.items()))
    return f"%{{\n{entries}}}\n"


def main(argv: list[str]) -> int:
    """Checksum every expected archive."""
    parser = argparse.ArgumentParser(description="Write the checksum file of the Hex package.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    arguments = parser.parse_args(argv)
    names = platforms.expand_assets(platforms.load().bindings["elixir"], arguments.version)
    missing = [name for name in names if not (arguments.artifacts / name).is_file()]
    if missing or not names:
        print(f"::error::missing native archives: {', '.join(missing) or 'none is expected'}", file=sys.stderr)
        return 1
    arguments.output.write_text(render({name: digest(arguments.artifacts / name) for name in names}), encoding="utf-8")
    print(f"wrote {len(names)} checksums to {arguments.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
