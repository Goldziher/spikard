"""Run cargo-deny on the workspace and on every native crate the workspace excludes.

The excluded binding crates ship to users and have their own Cargo.lock, so a check of the workspace alone does not
read their dependencies. The list comes from `workspace.exclude` in the root Cargo.toml.

Checks every manifest before it exits, so that one log names every advisory. Exits 1 when a manifest fails.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CHECKS = ("advisories", "bans", "licenses", "sources")
# `wildcards = "deny"` rejects a path dependency without a version in a publishable crate, and alef writes this
# manifest that way. Drop the entry when alef emits the version or `publish = false`. ~keep
WITHOUT_BANS = frozenset({"packages/dart/rust/Cargo.toml"})


def manifests(root: Path) -> list[str]:
    """The root manifest, then each excluded crate; a glob names examples and test projects, which do not ship."""
    excluded = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["exclude"]
    crates = [f"{path}/Cargo.toml" for path in excluded if "*" not in path]
    if not crates:
        message = "workspace.exclude in Cargo.toml names no crate"
        raise ValueError(message)
    return ["Cargo.toml", *crates]


def command(root: Path, manifest: str) -> list[str]:
    """The cargo-deny call for one manifest."""
    checks = [check for check in CHECKS if check != "bans" or manifest not in WITHOUT_BANS]
    paths = ["--manifest-path", str(root / manifest), "--config", str(root / "deny.toml")]
    return ["cargo", "deny", *paths, "--locked", "--all-features", "check", *checks]


def main() -> int:
    """Check every manifest and report the ones that failed."""
    if shutil.which("cargo") is None:
        print("cargo is not on PATH", file=sys.stderr)
        return 1
    paths = manifests(ROOT)
    failed = []
    for manifest in paths:
        print(f"cargo deny: {manifest}", flush=True)
        if subprocess.run(command(ROOT, manifest), cwd=ROOT, check=False).returncode != 0:
            failed.append(manifest)
    for manifest in failed:
        print(f"cargo deny failed for {manifest}", file=sys.stderr)
    print(f"checked {len(paths)} manifests, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
