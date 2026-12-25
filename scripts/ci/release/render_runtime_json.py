"""Render the NuGet runtime.json from the runtime libraries that were built.

usage: render_runtime_json.py --version 1.2.3 --runtimes packages/csharp/Spikard/runtimes --output runtime.json

Each RID maps to its own Spikard.runtime.<rid> package. A musl RID appears only when a musl library was built: a
glibc library restores on Alpine and then fails to load. Fails when the built RIDs are not the ones platforms.toml
lists, so a missing build cannot ship.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import platforms

PACKAGE = "Spikard"


def built_rids(runtimes: Path) -> list[str]:
    """The RIDs whose native directory holds a file."""
    return sorted(
        path.name for path in runtimes.glob("*") if any(file.is_file() for file in (path / "native").glob("*"))
    )


def render(rids: list[str], version: str) -> str:
    """The runtime graph for the given RIDs."""
    graph = {rid: {PACKAGE: {f"{PACKAGE}.runtime.{rid}": version}} for rid in rids}
    return json.dumps({"runtimes": graph}, indent=2) + "\n"


def main(argv: list[str]) -> int:
    """Compare the built RIDs with the matrix, then write the file."""
    parser = argparse.ArgumentParser(description="Render the NuGet runtime.json.")
    parser.add_argument("--version", required=True)
    parser.add_argument("--runtimes", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    arguments = parser.parse_args(argv)
    expected = sorted(target.names["nuget"] for target in platforms.load().bindings["csharp"].targets)
    built = built_rids(arguments.runtimes)
    print(f"built {len(built)} of {len(expected)} runtimes: {', '.join(built) or 'none'}")
    if built != expected:
        print(f"::error::expected the runtimes {', '.join(expected)}", file=sys.stderr)
        return 1
    arguments.output.write_text(render(built, arguments.version), encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
