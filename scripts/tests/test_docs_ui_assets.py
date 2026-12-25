"""Tests for the script that checks and updates the pinned documentation UI assets."""

from __future__ import annotations

import contextlib
import functools
import io
import sys
import tarfile
import unittest
from datetime import UTC, datetime
from pathlib import Path
from typing import TYPE_CHECKING
from unittest import mock

if TYPE_CHECKING:
    from collections.abc import Callable

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import docs_ui_assets as assets  # noqa: E402

NOW = datetime(2026, 6, 30, tzinfo=UTC)
OLD, RECENT = "2026-06-01T00:00:00.000Z", "2026-06-29T00:00:00.000Z"
NEW_CONTENT = b"content of 1.10.0"
SOURCE = """struct Asset {
    package: &'static str,
}

const JS: Asset = Asset {
    package: "ui",
    version: "1.2.0",
    file: "dist/ui.js",
    integrity: "sha384-old",
};
"""


def tarball(files: dict[str, bytes]) -> bytes:
    """An npm tarball."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
        for name, content in files.items():
            member = tarfile.TarInfo(f"package/{name}")
            member.size = len(content)
            archive.addfile(member, io.BytesIO(content))
    return buffer.getvalue()


def failure(run: Callable[[], object]) -> str:
    """The message of the AssetError that `run` raises."""
    try:
        run()
    except assets.AssetError as error:
        return str(error)
    message = "no AssetError"
    raise AssertionError(message)


class DocsUiAssetsTest(unittest.TestCase):
    """Run the commands against a registry in memory."""

    def setUp(self) -> None:
        """Publish the pinned version and capture the output."""
        self.responses: dict[str, bytes] = {}
        self.metadata = {"name": "ui", "versions": {}, "time": {}}
        self.publish("1.2.0", OLD)
        patches = (
            mock.patch.object(assets, "fetch", self.responses.__getitem__),
            mock.patch.object(assets, "fetch_metadata", return_value=self.metadata),
        )
        for patch in patches:
            patch.start()
            self.addCleanup(patch.stop)
        output = contextlib.redirect_stdout(io.StringIO())
        self.output = output.__enter__()
        self.addCleanup(output.__exit__, None, None, None)

    def publish(self, version: str, time: str, *, file: str = "dist/ui.js", deprecated: str = "") -> None:
        """Add a version to the registry."""
        url = f"{assets.REGISTRY}/ui/-/ui-{version}.tgz"
        self.responses[url] = tarball({file: f"content of {version}".encode()})
        dist = {"tarball": url, "integrity": assets.sri(self.responses[url], "sha512")}
        self.metadata["versions"][version] = {"dist": dist, **({"deprecated": deprecated} if deprecated else {})}
        self.metadata["time"][version] = time

    def test_reads_every_pin_in_the_rust_source(self) -> None:
        """Reads every pin in the rust source."""
        pins = assets.read_pins(assets.SOURCE.read_text(encoding="utf-8"))
        assert [(pin.package, pin.file) for pin in pins] == [
            ("swagger-ui-dist", "swagger-ui.css"),
            ("swagger-ui-dist", "swagger-ui-bundle.js"),
            ("redoc", "bundles/redoc.standalone.js"),
        ]

    def test_rejects_a_constant_it_cannot_read(self) -> None:
        """Rejects a constant it cannot read."""
        for source in ("", SOURCE.replace("integrity:", "hash:"), SOURCE + 'const X: Asset = Asset { package: "x" };'):
            with self.subTest(source=source):
                assert "the layout of the constants has changed" in failure(functools.partial(assets.read_pins, source))

    def test_sri_is_the_base64_digest(self) -> None:
        """SRI is the base64 digest."""
        # The example in the Subresource Integrity specification. ~keep
        assert (
            assets.sri(b"alert('Hello, world.');")
            == "sha384-H8BRh8j48O9oYatfu5AZzq6A9RINhZO5H16dQZngK7T62em8MUt1FLm52t+eX6xO"
        )

    def test_check_fails_on_a_wrong_hash_and_passes_on_the_right_one(self) -> None:
        """Check fails on a wrong hash and passes on the right one."""
        assert assets.check(SOURCE) == 1
        assert assets.check(SOURCE.replace("sha384-old", assets.sri(b"content of 1.2.0"))) == 0

    def test_check_rejects_a_tarball_that_is_not_the_published_one(self) -> None:
        """Check rejects a tarball that is not the published one."""
        self.metadata["versions"]["1.2.0"]["dist"]["integrity"] = "sha512-other"
        assert "does not match" in failure(lambda: assets.check(SOURCE))

    def test_outdated_ignores_releases_that_update_would_not_pick(self) -> None:
        """Outdated ignores releases that update would not pick."""
        self.publish("1.1.0", OLD)
        self.publish("1.3.0", RECENT)
        self.publish("1.4.0", OLD, deprecated="broken")
        self.publish("1.5.0-rc.1", OLD)
        self.publish("2.0.0", RECENT)
        assert assets.outdated(SOURCE, NOW) == 0
        assert "newest 1.2.0" in self.output.getvalue()

        self.publish("1.10.0", OLD)
        self.publish("1.9.0", OLD)
        assert assets.outdated(SOURCE, NOW) == 1
        assert "newest in this major version 1.10.0" in self.output.getvalue()

    def test_outdated_fails_on_a_major_version_that_is_not_reviewed(self) -> None:
        """Outdated fails on a major version that is not reviewed."""
        self.publish("2.0.0", OLD)
        assert assets.outdated(SOURCE, NOW) == 1
        assert "ui: major version 2 is not reviewed" in self.output.getvalue()

        with mock.patch.dict(assets.REVIEWED_MAJORS, {"ui": 2}):
            assert assets.outdated(SOURCE, NOW) == 0
            self.publish("3.0.0", OLD)
            assert assets.outdated(SOURCE, NOW) == 1
            assert "ui: major version 3 is not reviewed" in self.output.getvalue()

    def test_update_stays_in_the_pinned_major_version(self) -> None:
        """Update stays in the pinned major version."""
        self.publish("2.0.0", OLD)
        assert 'version: "1.2.0"' in assets.update(SOURCE, NOW, {})

    def test_update_writes_the_version_and_the_hash_and_nothing_else(self) -> None:
        """Update writes the version and the hash and nothing else."""
        self.publish("1.10.0", OLD)
        expected = SOURCE.replace("1.2.0", "1.10.0").replace("sha384-old", assets.sri(NEW_CONTENT))
        assert assets.update(SOURCE, NOW, {}) == expected

    def test_update_pins_a_requested_major_version(self) -> None:
        """Update pins a requested major version."""
        self.publish("2.0.0", RECENT)
        assert 'version: "2.0.0"' in assets.update(SOURCE, NOW, {"ui": "2.0.0"})

    def test_update_rejects_what_the_registry_does_not_have(self) -> None:
        """Update rejects what the registry does not have."""
        self.publish("2.0.0", OLD, file="moved.js")
        cases = (
            ({"ui": "9.9.9"}, "has no version"),
            ({"other": "1.0.0"}, "not a pinned package"),
            ({"ui": "2.0.0"}, "has no file dist/ui.js"),
        )
        for requested, message in cases:
            with self.subTest(requested=requested):
                assert message in failure(functools.partial(assets.update, SOURCE, NOW, requested))


if __name__ == "__main__":
    unittest.main()
