"""Exercise the Go module path and native archive checks against small repository trees."""

import contextlib
import importlib.util
import io
import tempfile
import unittest
from pathlib import Path
from types import ModuleType

ROOT = Path(__file__).resolve().parents[2]
ROOT_MODULE = "github.com/Goldziher/spikard"
MODULE = f"{ROOT_MODULE}/packages/go"

CONFIG = """\
[go_native]
asset_name = "spikard-go-ffi-{version}-{platform}.tar.gz"
targets = ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin"]
"""
INSTALLER = """\
const assetNameTemplate = "spikard-go-ffi-{version}-{platform}.tar.gz"

var publishedPlatforms = []string{
\t"linux-x86_64",
\t"macos-arm64",
}
"""
BINDING = """\
#cgo CFLAGS: -I${SRCDIR}/include
#cgo darwin,arm64 LDFLAGS: -L${SRCDIR}/.lib/macos-arm64 -lspikard_ffi
#cgo linux,amd64 LDFLAGS: -L${SRCDIR}/.lib/linux-x86_64 -lspikard_ffi
"""
WORKFLOW = """\
jobs:
  build-go-ffi:
    strategy:
      matrix:
        include:
          - { os: ubuntu-latest, platform: linux-x86_64, target: x86_64-unknown-linux-gnu }
          - { os: macos-26, platform: macos-arm64, target: aarch64-apple-darwin }

    steps:
      - with:
          archive-name: spikard-go-ffi-${{ needs.prepare.outputs.version }}-${{ matrix.platform }}.tar.gz
      - name: Write checksums
        run: |
          cd dist/go
          for archive in *.tar.gz; do
            sha256sum "$archive" > "$archive.sha256"
          done
      - uses: actions/upload-artifact@v7
        with:
          name: go-ffi-${{ matrix.platform }}
          path: |
            dist/go/*.tar.gz
            dist/go/*.tar.gz.sha256

  build-c-ffi:
    steps: []
"""
PLATFORMS = """\
[targets.x86_64-unknown-linux-gnu.names]
native = "linux-x86_64"

[targets.aarch64-apple-darwin.names]
native = "macos-arm64"

[bindings.go]
assets = ["spikard-go-ffi-{version}-{native}.tar.gz", "spikard-go-ffi-{version}-{native}.tar.gz.sha256"]
"""


def load(name: str) -> ModuleType:
    """Import a check script by path."""
    spec = importlib.util.spec_from_file_location(name, ROOT / f"scripts/ci/go/{name}.py")
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class CheckCase(unittest.TestCase):
    """Give every case its own repository root."""

    def setUp(self) -> None:
        """Create the temporary root."""
        directory = tempfile.TemporaryDirectory(prefix="go-release-checks-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write(self, path: str, content: str) -> None:
        """Write one file under the root."""
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")


class ModulePathTests(CheckCase):
    """Cover the coordinates the module path check accepts and rejects."""

    def setUp(self) -> None:
        """Create every required path with correct content."""
        super().setUp()
        self.module_check = load("check_module_path").check
        self.write("AGENTS.md", "")
        self.write("README.md", f"`go get {MODULE}` and https://{ROOT_MODULE} and {MODULE}@v1.2.3\n")
        for path in (
            "alef.toml",
            "docs/index.md",
            "templates/readme/go.md",
            "packages/go/README.md",
            ".ai-rulez/rules/project.md",
            ".github/workflows/publish.yaml",
            "e2e/ergonomic/go/go.mod",
        ):
            self.write(path, "")

    def check(self) -> tuple[int, int, list[str]]:
        """Run the check without its progress output."""
        with contextlib.redirect_stdout(io.StringIO()):
            return self.module_check(self.root)

    def test_accepts_the_module_path_repository_urls_and_module_tags(self) -> None:
        """Repository URLs and packages/go tags are not module coordinates of the root."""
        self.write("docs/index.md", f"git@{ROOT_MODULE}, https://{ROOT_MODULE}/releases, tag packages/go/v1.2.3\n")

        assert self.check() == (9, 2, [])

    def test_counts_the_escaped_proxy_path_and_the_badge_as_correct(self) -> None:
        """The proxy writes `!g` for `G`; variable tags with the module prefix are correct."""
        escaped = MODULE.replace("Goldziher", "!goldziher")
        self.write(
            "docs/index.md",
            f"https://proxy.golang.org/{escaped}/@v/v1.info\n"
            f"https://pkg.go.dev/badge/{MODULE}.svg\n"
            "packages/go/v$VERSION and packages/go/v{{ version }}\n",
        )

        assert self.check() == (9, 4, [])

    def test_names_the_scanned_source_of_an_absent_generated_file(self) -> None:
        """AGENTS.md is not tracked, so a CI log must show it was not read."""
        (self.root / "AGENTS.md").unlink()
        output = io.StringIO()

        with contextlib.redirect_stdout(output):
            files, _, _ = self.module_check(self.root)

        assert files == 8
        assert output.getvalue() == "AGENTS.md: not present, scanned its source .ai-rulez/rules\n"

    def test_scans_the_ergonomic_smoke_app(self) -> None:
        """Its go.mod requires the binding and needs the module path too."""
        self.write("e2e/ergonomic/go/go.mod", f"module smoke\n\nrequire {ROOT_MODULE} v0.16.1\n")

        _, _, wrong = self.check()

        assert len(wrong) == 1, wrong
        assert wrong[0].startswith("e2e/ergonomic/go/go.mod:3: "), wrong

    def test_rejects_the_repository_root_as_a_module(self) -> None:
        """Every form the repository used for the wrong coordinate is reported."""
        for line in (
            f"go get {ROOT_MODULE}",
            f"go get {ROOT_MODULE}@latest",
            f'spikard "{ROOT_MODULE}"',
            f"| Go | `{ROOT_MODULE}` |",
            f"https://pkg.go.dev/{ROOT_MODULE}@v1.2.3",
            f"https://proxy.golang.org/{ROOT_MODULE.lower()}/@v/v1.2.3.info",
            f"https://proxy.golang.org/{ROOT_MODULE.replace('Goldziher', '!goldziher')}/@v/v1.info",
            f"https://pkg.go.dev/badge/{ROOT_MODULE}.svg",
            "git tag `go/vX.Y.Z`",
            'git tag "go/v$VERSION"',
            "git tag go/v${VERSION}",
            "git tag go/v{{ version }}",
            "git tag go/v<version>",
        ):
            with self.subTest(line=line):
                self.write("docs/index.md", f"intro\n{line}\n")
                _, _, wrong = self.check()
                assert len(wrong) == 1, wrong
                assert wrong[0].startswith("docs/index.md:2: "), wrong

    def test_skips_decision_records(self) -> None:
        """An ADR may quote the coordinate it rejects."""
        self.write("docs/adr/0036.md", f"`go get {ROOT_MODULE}` cannot resolve\n")

        assert self.check()[2] == []

    def test_fails_when_a_scanned_path_is_missing(self) -> None:
        """A renamed directory must not turn into a smaller scan."""
        (self.root / "alef.toml").unlink()

        try:
            self.check()
        except FileNotFoundError as error:
            received = str(error)
        else:
            raise AssertionError("expected a missing path to be rejected")
        assert "alef.toml" in received


class NativeAssetsTests(CheckCase):
    """Cover each place that can disagree with [go_native]."""

    def setUp(self) -> None:
        """Create a tree in which everything agrees."""
        super().setUp()
        module = load("check_native_assets")
        self.check = module.check
        self.platform_label = module.platform_label
        self.files = {
            module.CONFIG: CONFIG,
            module.INSTALLER: INSTALLER,
            module.BINDING: BINDING,
            module.WORKFLOW: WORKFLOW,
            module.PLATFORMS: PLATFORMS,
        }
        for path, content in self.files.items():
            self.write(path, content)

    def errors(self) -> list[str]:
        """Run the check without its progress output."""
        with contextlib.redirect_stdout(io.StringIO()):
            return self.check(self.root)

    def test_accepts_matching_files(self) -> None:
        """A tree in which every place agrees has no errors."""
        assert self.errors() == []

    def test_reports_each_disagreement(self) -> None:
        """Changing one place fails the check and names that place."""
        for path, old, new, expected in (
            ("spikard-http.toml", ', "aarch64-apple-darwin"', "", "matrix"),
            ("packages/go/cmd/setup/native_assets.go", "-go-ffi-", "-go-", "name"),
            ("packages/go/cmd/setup/native_assets.go", '\t"macos-arm64",\n', "", "platforms"),
            ("packages/go/binding.go", "macos-arm64", "macos-x86_64", "link flags"),
            (".github/workflows/publish.yaml", "platform: macos-arm64", "platform: macos", "matrix"),
            (".github/workflows/publish.yaml", "spikard-go-ffi-", "spikard-go-v", "archive name"),
            (".github/workflows/publish.yaml", "            dist/go/*.tar.gz.sha256\n", "", "uploads dist/go/"),
            (".github/workflows/publish.yaml", ' > "$archive.sha256"', "", "writes a .sha256 file"),
            ("platforms.toml", ', "spikard-go-ffi-{version}-{native}.tar.gz.sha256"', "", "assets"),
            ("platforms.toml", "macos-arm64", "macos-aarch64", "native names"),
            (".github/workflows/publish.yaml", "build-go-ffi:", "build-go:", "matrix"),
        ):
            with self.subTest(path=path, new=new, expected=expected):
                assert old in self.files[path]
                self.write(path, self.files[path].replace(old, new))
                errors = self.errors()
                self.write(path, self.files[path])
                assert any(path in error or path == "spikard-http.toml" for error in errors), errors
                assert any(expected in error for error in errors), errors

    def test_rejects_a_checksum_that_is_written_but_not_uploaded(self) -> None:
        """The artifact path must cover the checksum file of every archive."""
        old = "path: |\n            dist/go/*.tar.gz\n            dist/go/*.tar.gz.sha256\n"
        assert old in WORKFLOW
        self.write(".github/workflows/publish.yaml", WORKFLOW.replace(old, "path: dist/go/*.tar.gz\n"))

        errors = self.errors()

        assert len(errors) == 2, errors
        assert all("build-go-ffi uploads dist/go/" in error and ".sha256: found False" in error for error in errors)

    def test_rejects_a_checksum_that_only_a_comment_names(self) -> None:
        """Comments neither write nor upload a file."""
        workflow = WORKFLOW
        for old, new in (
            ('sha256sum "$archive" > "$archive.sha256"', '# TODO sha256sum "$archive" > "$archive.sha256"'),
            ("            dist/go/*.tar.gz.sha256\n", "            # dist/go/*.tar.gz.sha256\n"),
        ):
            assert old in workflow
            workflow = workflow.replace(old, new)
        self.write(".github/workflows/publish.yaml", workflow)

        errors = self.errors()

        assert len(errors) == 3, errors
        assert "writes a .sha256 file" in errors[0], errors

    def test_rejects_a_checksum_written_after_the_upload(self) -> None:
        """A checksum file created after the upload step is not in the artifact."""
        start = WORKFLOW.index("      - name: Write checksums\n")
        upload = WORKFLOW.index("      - uses: actions/upload-artifact@v7\n")
        end = WORKFLOW.index("\n  build-c-ffi:")
        reordered = WORKFLOW[:start] + WORKFLOW[upload:end] + WORKFLOW[start:upload] + WORKFLOW[end:]
        self.write(".github/workflows/publish.yaml", reordered)

        errors = self.errors()

        assert len(errors) == 1, errors
        assert "before upload" in errors[0], errors

    def test_checks_the_other_files_when_one_is_missing(self) -> None:
        """A missing installer must not hide a workflow mismatch."""
        (self.root / "packages/go/cmd/setup/native_assets.go").unlink()
        self.write(".github/workflows/publish.yaml", WORKFLOW.replace("spikard-go-ffi-", "spikard-go-v"))

        errors = self.errors()

        assert len(errors) == 2, errors
        assert errors[0] == "packages/go/cmd/setup/native_assets.go does not exist"
        assert "archive name" in errors[1], errors

    def test_rejects_an_empty_config(self) -> None:
        """No configured targets is an error, not a pass."""
        self.write("spikard-http.toml", "")

        assert len(self.errors()) == 1

    def test_labels_match_alef(self) -> None:
        """The labels equal alef's RustTarget::platform_for(Language::Go)."""
        for triple, label in (
            ("aarch64-unknown-linux-gnu", "linux-aarch64"),
            ("x86_64-unknown-linux-musl", "linux-x86_64-musl"),
            ("aarch64-apple-darwin", "macos-arm64"),
            ("x86_64-pc-windows-msvc", "windows-x86_64"),
        ):
            with self.subTest(triple=triple):
                assert self.platform_label(triple) == label


if __name__ == "__main__":
    unittest.main()
