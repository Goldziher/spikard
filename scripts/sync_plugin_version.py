"""Sync the coding-agent plugin version to the core ``Cargo.toml`` version.

``ai-rulez generate --plugin`` renders every per-runtime plugin manifest under
``plugin/`` from ``plugin/.ai-rulez/config.toml``'s ``[plugin].version``. This script
keeps that single source pinned to the crate version in ``Cargo.toml`` (the repo's
version source of truth), the same way ``alef sync-versions`` pins the alef-managed
binding manifests. Run via ``mise run version:sync`` (which then regenerates the bundles);
freshness of the generated bundles themselves is enforced by ``ai-rulez verify
--plugin`` in CI, so this script only writes the sources.

The skill, and the npm package that the MCP launcher and the Hermes bridge run, carry the same version.

Usage:
    python3 scripts/sync_plugin_version.py                 # apply
    python3 scripts/sync_plugin_version.py --check         # verify against Cargo.toml
    python3 scripts/sync_plugin_version.py --expect X.Y.Z  # verify all of them equal X.Y.Z

``--check`` answers "does plugin/ track core?" and is the gate CI runs on `main`.
``--expect`` additionally pins them to the version actually being released, and reads the
generated bundles too, so a release cannot ship a plugin, launcher or skill that lags the
tag it is built from. Both exit 1 on drift.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PLUGIN_CONFIG = ROOT / "plugin" / ".ai-rulez" / "config.plugins.toml"
if not PLUGIN_CONFIG.exists():
    PLUGIN_CONFIG = ROOT / "plugin" / ".ai-rulez" / "config.toml"
# ~keep Matches the `version` key of the `[plugin]` table only. The file also has a
# top-level ai-rulez schema `version = "4.0"` that must never be rewritten.
PLUGIN_VERSION_RE = re.compile(r'(\[plugin\][^\[]*?\nversion = ")([^"]*)(")', re.DOTALL)
PLUGIN = ROOT / "plugin"
SKILL_VERSION_RE = re.compile(r'(\n +version: ")([^"]*)(")')
LAUNCHER_VERSION_RE = re.compile(r"(--package=@spikard/cli@)(\S+)( )")
BRIDGE_VERSION_RE = re.compile(r'(\nCLI_PACKAGE = "@spikard/cli@)([^"]*)(")')
SOURCES = (
    (PLUGIN_CONFIG, PLUGIN_VERSION_RE),
    (PLUGIN / ".ai-rulez/skills/spikard/SKILL.md", SKILL_VERSION_RE),
    (PLUGIN_CONFIG, LAUNCHER_VERSION_RE),
    (PLUGIN / ".ai-rulez/hermes/index.py", BRIDGE_VERSION_RE),
)
GENERATED = (
    (PLUGIN / "plugin.json", re.compile(r'(\n  "version": ")([^"]*)(")')),
    (PLUGIN / ".mcp.json", LAUNCHER_VERSION_RE),
    (PLUGIN / ".hermes/plugins/spikard/hermes.py", BRIDGE_VERSION_RE),
    (ROOT / "skills/spikard/SKILL.md", re.compile(r'(\n +version: "?)([^"\s]*)("?)')),
)
SYNC_HINT = "run `mise run version:sync` to re-pin the plugin and regenerate its bundles"


def core_version() -> str:
    """Read the workspace crate version from ``Cargo.toml``."""
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'(?m)^version = "([^"]+)"', text)
    if not match:
        sys.exit("could not read version from Cargo.toml")
    return match.group(1)


def find_version(path: Path, pattern: re.Pattern[str]) -> str:
    """Read the version that ``pattern`` finds in ``path``."""
    match = pattern.search(path.read_text(encoding="utf-8"))
    if not match:
        sys.exit(f"could not read the version from {path.relative_to(ROOT)}")
    return match.group(2)


def transform(version: str, path: Path, pattern: re.Pattern[str]) -> tuple[str, str]:
    """Return the content of ``path`` and the same content with ``version``.

    In the plugin config, the pattern matches the ``[plugin]`` table and not the top-level ai-rulez
    schema ``version = "4.0"``. The version is the native/semver form, which is also what ai-rulez
    expects; ai-rulez renders the PEP 440 form for the Hermes wheel.
    """
    original = path.read_text(encoding="utf-8")
    # ~keep Assert the pattern matched something. ``main`` reads an unchanged file as
    # "already in sync", and a substitution that matched nothing produces exactly the same
    # unchanged file -- so if a file is ever reshaped, ``--check`` would keep passing while
    # its version silently stopped tracking core, and the release would ship whatever version
    # was last written by hand. Fail here instead. Do not replace this with an after-the-fact
    # check that the file contains the expected version: that is satisfied both by a successful
    # rewrite and by a file that was already correct for the wrong reason.
    updated, count = pattern.subn(rf"\g<1>{version}\g<3>", original, count=1)
    if count != 1:
        sys.exit(f"{path.relative_to(ROOT)}: no version matched, so it is no longer being synced. {SYNC_HINT}")
    return original, updated


def parse_expect(argv: list[str]) -> str | None:
    """Return the version passed to ``--expect``, or ``None`` when absent."""
    for index, arg in enumerate(argv):
        if arg == "--expect":
            if index + 1 >= len(argv):
                sys.exit("--expect requires a version argument")
            return argv[index + 1]
        if arg.startswith("--expect="):
            return arg.split("=", 1)[1]
    return None


def report_drift(expected: str, found: list[tuple[str, str]]) -> int:
    """Print every version that disagrees with ``expected`` and return the exit code."""
    drift = [(name, version) for name, version in found if version != expected]
    if not drift:
        print(f"{len(found)} versions are {expected}")
        return 0
    print(f"plugin/core version drift — expected {expected}")
    for name, version in drift:
        print(f"  {name} -> {version}")
    print(SYNC_HINT)
    return 1


def main() -> int:
    """Synchronize or verify the plugin versions against the core and release tag."""
    argv = sys.argv[1:]
    expect = parse_expect(argv)
    core = core_version()

    if expect is not None or "--check" in argv:
        files = SOURCES if expect is None else (*SOURCES, *GENERATED)
        found = [(str(path.relative_to(ROOT)), find_version(path, pattern)) for path, pattern in files]
        return report_drift(expect or core, [("Cargo.toml", core), *found])

    for path, pattern in SOURCES:
        original, updated = transform(core, path, pattern)
        if original != updated:
            path.write_text(updated, encoding="utf-8")
            print(f"synced {path.relative_to(ROOT)} -> {core}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
