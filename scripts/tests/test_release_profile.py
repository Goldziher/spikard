"""Compare the release profile of each native crate outside the workspace with that of the root Cargo.toml."""

import tomllib
import unittest
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
COPIES = (
    "crates/spikard-php/Cargo.toml",
    "packages/dart/rust/Cargo.toml",
    "packages/elixir/native/spikard_nif/Cargo.toml",
    "packages/ruby/ext/spikard_rb/native/Cargo.toml",
)


def release_profile(name: str) -> dict[str, Any] | None:
    """The `[profile.release]` table of one manifest."""
    manifest = tomllib.loads((ROOT / name).read_text(encoding="utf-8"))
    return manifest.get("profile", {}).get("release")


class ReleaseProfileTests(unittest.TestCase):
    """Cargo reads the profiles of a workspace root only, so these crates carry a copy."""

    def test_copies_equal_the_root_profile(self) -> None:
        """Regenerate with `mise run alef:generate` after a change of the root profile."""
        expected = release_profile("Cargo.toml")
        assert expected
        for name in COPIES:
            with self.subTest(manifest=name):
                assert release_profile(name) == expected, f"{name} differs from [profile.release] in Cargo.toml"


if __name__ == "__main__":
    unittest.main()
