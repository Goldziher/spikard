"""Move the PHP extension from `exclude` to `members` in the root manifest, for the release job that builds it."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CRATE = '    "crates/spikard-php",\n'


def add_member(manifest: str) -> str:
    """Return the manifest with the extension as a workspace member."""
    if manifest.count(CRATE) != 1 or "members = [\n" not in manifest:
        message = "the root manifest does not list crates/spikard-php where this script expects it"
        raise ValueError(message)
    return manifest.replace(CRATE, "").replace("members = [\n", "members = [\n" + CRATE, 1)


if __name__ == "__main__":
    path = ROOT / "Cargo.toml"
    path.write_text(add_member(path.read_text(encoding="utf-8")), encoding="utf-8")
