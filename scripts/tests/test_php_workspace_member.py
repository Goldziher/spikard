"""Show that the release step moves the PHP extension into the workspace of the root manifest."""

import importlib.util
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("member", ROOT / "scripts/ci/release/php_workspace_member.py")
MEMBER = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MEMBER)


class PhpWorkspaceMemberTests(unittest.TestCase):
    """Run the edit on the committed manifest."""

    def test_should_make_the_extension_a_member(self) -> None:
        """The crate is a member and no longer excluded."""
        manifest = MEMBER.add_member((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        workspace = tomllib.loads(manifest)["workspace"]

        assert "crates/spikard-php" in workspace["members"]
        assert "crates/spikard-php" not in workspace["exclude"]

    def test_should_fail_when_the_manifest_does_not_exclude_the_extension(self) -> None:
        """A manifest of another shape stops the release job instead of building nothing."""
        message = ""
        try:
            MEMBER.add_member('[workspace]\nmembers = [\n    "crates/spikard",\n]\n')
        except ValueError as error:
            message = str(error)

        assert "spikard-php" in message


if __name__ == "__main__":
    unittest.main()
