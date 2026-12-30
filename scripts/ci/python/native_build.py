"""Build the native code that the binding tests of every language share: the C library and the mock server.

usage: native_build.py {ffi,mock-server} ...

The `before` commands in alef.toml run this. ci-bindings.yaml builds both once and hands the files to each Linux leg,
which sets SPIKARD_PREBUILT. Then this builds nothing, and fails when a file is missing.
"""

from __future__ import annotations

import os
import subprocess
import sys
from pathlib import Path
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[3]
PREBUILT = "SPIKARD_PREBUILT"
SHARED = "dylib" if sys.platform == "darwin" else "so"


class Build(NamedTuple):
    """A cargo command and the files other commands read afterwards."""

    command: list[str]
    files: tuple[str, ...]


BUILDS = {
    "ffi": Build(
        ["cargo", "build", "--locked", "--release", "-p", "spikard-ffi"],
        (f"target/release/libspikard_ffi.{SHARED}", "target/release/libspikard_ffi.a"),
    ),
    "mock-server": Build(
        ["cargo", "build", "--manifest-path", "e2e/rust/Cargo.toml", "--bin", "mock-server", "--release"],
        ("e2e/rust/target/release/mock-server",),
    ),
}


def missing(names: list[str], root: Path) -> list[str]:
    """The files of the builds that do not exist or are empty."""
    files = [file for name in names for file in BUILDS[name].files]
    return [file for file in files if not (root / file).is_file() or not (root / file).stat().st_size]


def use_prebuilt(names: list[str], root: Path) -> int:
    """Check the files that another job built."""
    if absent := missing(names, root):
        print(f"::error::{PREBUILT} is set, but there is no {', '.join(absent)}", file=sys.stderr)
        return 1
    for name in names:
        for file in BUILDS[name].files:
            # A workflow artifact does not keep the executable bit. ~keep
            (root / file).chmod(0o755)
            print(f"using the prebuilt {file}")
    return 0


def main(argv: list[str], root: Path = ROOT) -> int:
    """Build each named part, or check that it is there."""
    names = argv[1:]
    if not names or not set(names) <= BUILDS.keys():
        print(f"usage: native_build.py {{{','.join(BUILDS)}}} ...", file=sys.stderr)
        return 2
    if os.environ.get(PREBUILT):
        return use_prebuilt(names, root)
    for name in names:
        if status := subprocess.run(BUILDS[name].command, cwd=root, check=False).returncode:
            return status
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
