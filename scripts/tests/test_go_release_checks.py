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
      - with:
          path: |
            dist/go/*.tar.gz
            dist/go/*.tar.gz.sha256

  upload-release-assets:
    steps:
      - with:
          assets: |
            spikard-*-ffi-*.tar.gz
            spikard-*-ffi-*.tar.gz.sha256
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
        self.check = load("check_module_path").check
        self.write("README.md", f"`go get {MODULE}` and https://{ROOT_MODULE} and {MODULE}@v1.2.3\n")
        for path in (
            "alef.toml",
            "docs/index.md",
            "templates/readme/go.md",
            "packages/go/README.md",
            ".ai-rulez/rules/project.md",
            ".github/workflows/publish.yaml",
        ):
            self.write(path, "")

    def test_accepts_the_module_path_repository_urls_and_module_tags(self) -> None:
        """Repository URLs and packages/go tags are not module coordinates of the root."""
        self.write("docs/index.md", f"git@{ROOT_MODULE}, https://{ROOT_MODULE}/releases, tag packages/go/v1.2.3\n")

        assert self.check(self.root) == (7, 2, [])

    def test_rejects_the_repository_root_as_a_module(self) -> None:
        """Every form the repository used for the wrong coordinate is reported."""
        for line in (
            f"go get {ROOT_MODULE}",
            f"go get {ROOT_MODULE}@latest",
            f'spikard "{ROOT_MODULE}"',
            f"| Go | `{ROOT_MODULE}` |",
            f"https://pkg.go.dev/{ROOT_MODULE}@v1.2.3",
            f"https://proxy.golang.org/{ROOT_MODULE.lower()}/@v/v1.2.3.info",
            "git tag `go/vX.Y.Z`",
        ):
            with self.subTest(line=line):
                self.write("docs/index.md", f"intro\n{line}\n")
                _, _, wrong = self.check(self.root)
                assert len(wrong) == 1, wrong
                assert wrong[0].startswith("docs/index.md:2: "), wrong

    def test_skips_decision_records(self) -> None:
        """An ADR may quote the coordinate it rejects."""
        self.write("docs/adr/0036.md", f"`go get {ROOT_MODULE}` cannot resolve\n")

        assert self.check(self.root)[2] == []

    def test_fails_when_a_scanned_path_is_missing(self) -> None:
        """A renamed directory must not turn into a smaller scan."""
        (self.root / "alef.toml").unlink()

        try:
            self.check(self.root)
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
            (".github/workflows/publish.yaml", "            dist/go/*.tar.gz.sha256\n", "", "handles .sha256"),
            (
                ".github/workflows/publish.yaml",
                "            spikard-*-ffi-*.tar.gz.sha256\n",
                "",
                "macos-arm64.tar.gz.sha256",
            ),
            (".github/workflows/publish.yaml", "build-go-ffi:", "build-go:", "matrix"),
        ):
            with self.subTest(path=path, new=new, expected=expected):
                assert old in self.files[path]
                self.write(path, self.files[path].replace(old, new))
                errors = self.errors()
                self.write(path, self.files[path])
                assert any(path in error or path == "spikard-http.toml" for error in errors), errors
                assert any(expected in error for error in errors), errors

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
