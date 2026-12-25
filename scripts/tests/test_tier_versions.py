"""Tests for the version each binding publishes."""

from __future__ import annotations

import io
import re
import shutil
import sys
import tempfile
import tomllib
import unittest
from collections.abc import Callable
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))
sys.path.insert(0, str(ROOT / "crates/spikard-cli/scripts"))

import changelog  # noqa: E402
import generate_coordinates  # noqa: E402
import platforms  # noqa: E402
import release_manifest  # noqa: E402
import tier_versions  # noqa: E402
import verify_registries  # noqa: E402

TIERS = {
    **dict.fromkeys(("python", "typescript", "ruby"), 1),
    **dict.fromkeys(("php", "elixir", "go", "java", "kotlin", "csharp", "ffi"), 2),
    **dict.fromkeys(("swift", "dart", "zig", "wasm", "kotlin_android"), 3),
}
WORKSPACE = changelog.workspace_version(ROOT)
CRATES = platforms.load(ROOT).registries["crates"].packages


def tier_table(tiers: dict[str, int]) -> str:
    """The part of alef.toml that holds the tiers."""
    entries = (f"[crates.readme.languages.{key}]\ntier = {tier}\n" for key, tier in tiers.items())
    return "[[crates]]\n" + "".join(entries)


class TierVersionTests(unittest.TestCase):
    """Tier 2 and Tier 3 packages carry a pre-release marker from 1.0.0 on."""

    def setUp(self) -> None:
        """A copy of the manifests, with the tiers of ADR 0026."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        entries = (*tier_versions.MANIFESTS, *tier_versions.PINS)
        crates = {f"crates/{crate}/Cargo.toml" for crate in CRATES}
        for path in {"platforms.toml", *crates, *(entry.path for entry in entries)}:
            (self.root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(ROOT / path, self.root / path)
        self.edit("alef.toml", lambda _: tier_table(TIERS))

    def edit(self, path: str, change: Callable[[str], str]) -> None:
        """Change one file."""
        file = self.root / path
        before = file.read_text(encoding="utf-8") if file.exists() else ""
        after = change(before)
        assert after != before, f"the edit of {path} changed nothing"
        file.write_text(after, encoding="utf-8")

    def set_workspace(self, version: str) -> None:
        """Do what `alef sync-versions` does: one version in every manifest."""
        for path in {entry.path for entry in tier_versions.MANIFESTS}:
            self.edit(path, lambda text: text.replace(WORKSPACE, version))

    def run_script(self, *arguments: str) -> tuple[int, str]:
        """Run the script on the copy; returns the exit code and what it printed."""
        output = io.StringIO()
        with redirect_stdout(output), redirect_stderr(output):
            code = tier_versions.main(["--root", str(self.root), *arguments])
        return code, output.getvalue()

    def files(self) -> dict[str, str]:
        """The text of every file of the copy."""
        return {str(path): path.read_text(encoding="utf-8") for path in self.root.rglob("*") if path.is_file()}

    def test_the_derived_version(self) -> None:
        """Only a final version from 1.0.0 on is marked, and only for Tier 2 and Tier 3."""
        for version, tier, expected in (
            ("1.0.0", 1, "1.0.0"),
            ("1.0.0", 2, "1.0.0-rc.100"),
            ("1.4.2", 3, "1.4.2-rc.100"),
            ("1.0.0-rc.4", 2, "1.0.0-rc.4"),
            ("0.18.0", 3, "0.18.0"),
        ):
            assert tier_versions.tier_version(version, tier) == expected
            assert platforms.VERSION.fullmatch(expected)
        for version in ("1.0", "1.0.0-preview.1", "1.0.0-rc.100"):
            code, output = self.run_script("version", "python", f"--version={version}")
            assert code == 1
            assert version in output

    def test_the_check_passes_and_counts_the_manifests(self) -> None:
        """The committed manifests pass, and the counts are printed."""
        code, output = self.run_script("check")
        assert code == 0, output
        assert "examined 19 manifests, expected 19, 15 bindings with a tier" in output
        assert "as 1.0.0, 11 manifests carry the marker and 8 do not" in output

    def test_a_dropped_manifest_fails(self) -> None:
        """A shorter list does not pass."""
        with mock.patch.object(tier_versions, "MANIFESTS", tier_versions.MANIFESTS[:-1]):
            code, output = self.run_script("check")
        assert code == 1
        assert "examined 18 manifests, expected 19" in output

    def test_each_stripped_marker_fails(self) -> None:
        """Every Tier 2 and Tier 3 manifest is stripped on its own."""
        self.set_workspace("1.0.0")
        versions = tier_versions.published_versions("1.0.0", self.root)
        languages = tuple({entry.language for entry in tier_versions.MANIFESTS if entry.language})
        tier_versions.stamp(self.root, "1.0.0", languages, versions)
        assert tier_versions.wrong_manifests(self.root, "1.0.0", versions) == []
        stripped = 0
        for entry in tier_versions.MANIFESTS:
            if entry.language is None or TIERS[entry.language] == 1:
                assert tier_versions.read_version(self.root, entry) == "1.0.0"
                continue
            tier_versions.write_manifest(self.root, entry, "1.0.0-rc.100", "1.0.0")
            errors = tier_versions.wrong_manifests(self.root, "1.0.0", versions)
            message = f"{entry.path} has the version 1.0.0 without the pre-release marker, expected 1.0.0-rc.100"
            assert errors == [message]
            tier_versions.write_manifest(self.root, entry, "1.0.0", "1.0.0-rc.100")
            stripped += 1
        assert stripped == 11

    def test_write_is_repeatable_and_keeps_the_release_urls(self) -> None:
        """A second run changes nothing, and the package still finds the files of the release."""
        self.set_workspace("1.0.0")
        code, output = self.run_script("write", "elixir", "dart")
        assert (code, "4 edits" in output) == (0, True), output
        native = (self.root / tier_versions.NATIVE_EX).read_text(encoding="utf-8")
        assert '/releases/download/v1.0.0",' in native
        assert 'version: "1.0.0",' in native
        written = self.files()
        code, output = self.run_script("write", "elixir", "dart")
        assert (code, "0 edits" in output) == (0, True), output
        assert self.files() == written

    def test_a_promotion_is_one_line(self) -> None:
        """The marker goes away when the tier becomes 1."""
        self.set_workspace("1.0.0")
        section = "[crates.readme.languages.java]\ntier = "
        assert tier_versions.published_versions("1.0.0", self.root)["java"] == "1.0.0-rc.100"
        self.edit("alef.toml", lambda text: text.replace(f"{section}2", f"{section}1"))
        assert self.run_script("version", "java") == (0, "1.0.0\n")
        assert "0 edits" in self.run_script("write", "java")[1]

    def test_a_missing_or_unknown_tier_fails(self) -> None:
        """No binding is published with a guessed tier."""
        for change, message in (
            (lambda text: text.replace("[crates.readme.languages.zig]\ntier = 3\n", ""), "for zig"),
            (lambda text: text.replace("tier = 3", "tier = 4", 1), "has no tier 1, 2 or 3"),
            (lambda text: text + "[crates.readme.languages.perl]\ntier = 3\n", "tier for perl"),
        ):
            self.edit("alef.toml", lambda _: tier_table(TIERS) + "\n")
            self.edit("alef.toml", change)
            code, output = self.run_script("check")
            assert code == 1
            assert message in output, output

    def test_a_promotion_adds_the_platforms_of_tier_1(self) -> None:
        """platforms.toml has no tier of its own, so the same line decides what is built."""
        before = {target.triple for target in platforms.load(self.root).bindings["java"].targets}
        self.edit("alef.toml", lambda text: text.replace("languages.java]\ntier = 2", "languages.java]\ntier = 1"))
        java = platforms.load(self.root).bindings["java"]
        assert java.tier == 1
        added = {target.triple for target in java.targets} - before
        assert added == {"x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl"}

    def test_a_second_tier_for_a_language_fails(self) -> None:
        """A tier in platforms.toml could contradict the one in alef.toml."""
        assert platforms.load(self.root).bindings["cli"].tier == 2
        self.edit("platforms.toml", lambda text: text.replace("[bindings.go]\n", "[bindings.go]\ntier = 1\n"))
        code, output = self.run_script("check")
        assert code == 1
        assert "go has a tier in platforms.toml; alef.toml is the only place for it" in output

    def test_a_stale_manifest_or_crate_fails(self) -> None:
        """A manifest with another version is reported, and never overwritten."""
        self.edit("packages/zig/build.zig.zon", lambda text: text.replace(WORKSPACE, "0.1.0"))
        self.edit(
            "crates/spikard-core/Cargo.toml", lambda text: text.replace("version.workspace = true", 'version = "0.1.0"')
        )
        code, output = self.run_script("check")
        assert code == 1
        assert f"packages/zig/build.zig.zon has the version 0.1.0, expected {WORKSPACE}" in output
        assert "crates/spikard-core/Cargo.toml does not inherit" in output
        assert self.run_script("write", "zig")[0] == 1

    def test_a_preview_crate_has_a_version_below_1_0(self) -> None:
        """It never inherits the workspace version, which the check finds before 1.0.0 too."""
        manifest = "crates/spikard-graphql/Cargo.toml"
        self.edit(manifest, lambda text: text.replace(f'\nversion = "{WORKSPACE}"', "\nversion.workspace = true"))
        code, output = self.run_script("check")
        assert code == 1
        assert f"{manifest} is a preview crate and must have the version {WORKSPACE} of its own" in output
        crates = platforms.load(self.root).registries["crates"]
        assert crates.version_of("spikard-graphql", "1.0.0") == "0.100.0"
        assert crates.version_of("spikard", "1.0.0") == "1.0.0"
        for version, expected in (
            ("0.18.0", "0.18.0"),
            ("0.19.0-rc.1", "0.19.0-rc.1"),
            ("1.0.0-rc.1", "0.100.0-rc.1"),
            ("1.2.3", "0.102.3"),
            ("2.0.0", "0.200.0"),
        ):
            assert platforms.preview_version(version) == expected
        for version, message in (("1.100.0", "the minor number must be below 100"), ("1.2", "must look like 1.2.3")):
            try:
                accepted = platforms.preview_version(version)
            except platforms.PlatformError as error:
                accepted = str(error)
            assert message in accepted
        files = release_manifest.package_files(platforms.load(ROOT), "1.0.0")
        assert {"spikard-1.0.0.crate", "spikard-graphql-0.100.0.crate"} <= set(files)

    def test_the_table_of_the_cli_has_the_tiers_of_alef_toml(self) -> None:
        """The committed table is current, and a promotion in alef.toml alone changes it."""
        with generate_coordinates.ALEF_TOML.open("rb") as source:
            crate = tomllib.load(source)["crates"][0]
        committed = generate_coordinates.TABLE.read_text(encoding="utf-8")
        assert generate_coordinates.render(crate) == committed
        languages = crate["readme"]["languages"]
        for tier, variant in ((1, "Stable"), (2, "Preview"), (3, "Experimental")):
            languages["go"]["tier"] = tier
            entry = generate_coordinates.render(crate).split("pub const GO:")[1].split("};")[0]
            assert f"tier: Some(SupportTier::{variant})," in entry
        for tier in (None, 4):
            languages["go"]["tier"] = tier
            try:
                accepted = generate_coordinates.render(crate)
            except SystemExit as error:
                accepted = str(error)
            assert accepted == f"alef.toml has no tier 1, 2 or 3 for go, but {tier}"

    def test_a_binding_without_a_manifest_cannot_be_written(self) -> None:
        """The reason is part of the message."""
        code, output = self.run_script("write", "php")
        assert code == 1
        assert "Packagist reads the version from the release tag" in output

    def test_every_registry_is_asked_for_the_tier_version(self) -> None:
        """The registry check and the artifact gate expect the same versions."""
        versions = tier_versions.published_versions("1.0.0", self.root)
        registries = platforms.load(ROOT).registries
        wanted = {key: tier_versions.registry_version(key, "1.0.0", self.root) for key in registries}
        marked = {key for key, version in wanted.items() if version == "1.0.0-rc.100"}
        assert marked == {"go", "hex", "maven-android", "maven-java", "maven-kotlin", "npm-wasm", "nuget", "pub"}
        assert {wanted[key] for key in registries if key not in marked} == {"1.0.0"}
        with mock.patch.object(tier_versions, "tiers", return_value=TIERS):
            files = release_manifest.package_files(platforms.load(ROOT), "1.0.0")
        assert {
            "spikard-node-1.0.0.tgz",
            f"spikard-node-wasm-{versions['wasm']}.tgz",
            f"spikard-{versions['elixir']}.tar",
            f"Spikard.{versions['csharp']}.nupkg",
            f"Spikard.runtime.win-x64.{versions['csharp']}.nupkg",
        } <= set(files)

    def test_verify_asks_with_the_tier_version(self) -> None:
        """The command line takes the workspace version."""
        asked = []
        with (
            mock.patch.object(tier_versions, "tiers", return_value=TIERS),
            mock.patch.object(verify_registries, "verify", side_effect=lambda *call: asked.append(call[1]) or []),
            redirect_stdout(io.StringIO()),
        ):
            assert verify_registries.main(["--version=1.0.0", "hex", "pypi"]) == 0
        assert asked == ["1.0.0-rc.100", "1.0.0"]

    def test_every_publishing_job_stamps_its_manifest(self) -> None:
        """A job that builds or publishes a marked package writes the version first."""
        workflow = (ROOT / ".github/workflows/publish.yaml").read_text(encoding="utf-8")
        stamped = re.findall(r"tier_versions\.py write ([\w ]+)", workflow)
        languages = {language for names in stamped for language in names.split()}
        assert languages == {entry.language for entry in tier_versions.MANIFESTS if entry.language} - {
            "python",
            "ruby",
            "typescript",
        }


if __name__ == "__main__":
    unittest.main()
