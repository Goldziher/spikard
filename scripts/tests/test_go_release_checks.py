"""Exercise the Go module path and native archive checks against small repository trees."""

import contextlib
import hashlib
import importlib.util
import io
import os
import re
import struct
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path
from types import ModuleType
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/release"))

import tier_versions  # noqa: E402

ROOT_MODULE = "github.com/Goldziher/spikard"
MODULE = f"{ROOT_MODULE}/packages/go"

CONFIG = """\
[go_native]
asset_name = "spikard-go-ffi-{version}-{platform}.tar.gz"
targets = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
"""
INSTALLER = """\
const assetNameTemplate = "spikard-go-ffi-{version}-{platform}.tar.gz"

var publishedPlatforms = []string{
\t"linux-x86_64",
\t"linux-aarch64",
\t"macos-arm64",
\t"windows-x86_64",
}
"""
BINDING = """\
#cgo CFLAGS: -I${SRCDIR}/include
#cgo darwin,arm64 LDFLAGS: -L${SRCDIR}/.lib/macos-arm64 -lspikard_ffi
#cgo linux,amd64 LDFLAGS: -L${SRCDIR}/.lib/linux-x86_64 -lspikard_ffi
#cgo linux,arm64 LDFLAGS: -L${SRCDIR}/.lib/linux-aarch64 -lspikard_ffi
#cgo windows,amd64 LDFLAGS: -L${SRCDIR}/.lib/windows-x86_64 -lspikard_ffi
"""
SETUP = """\
func linkerFlags(cacheDir, link string, includeDynamicLibrary bool) (string, error) {
\t// Go refuses a backslash in a #cgo line.
\tcacheDir = filepath.ToSlash(cacheDir)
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
            "refs/tags/go/v$VERSION",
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
    """Cover each place that can disagree with platforms.toml, against the committed workflows."""

    def setUp(self) -> None:
        """Create a tree in which everything agrees."""
        super().setUp()
        self.module = load("check_native_assets")
        self.files = {
            self.module.CONFIG: CONFIG,
            self.module.INSTALLER: INSTALLER,
            self.module.BINDING: BINDING,
            self.module.SETUP: SETUP,
        }
        for path in (self.module.MATRIX, self.module.TIERS, self.module.WORKFLOW, self.module.RELEASED_WORKFLOW):
            self.files[path] = (ROOT / path).read_text(encoding="utf-8")
        for path, content in self.files.items():
            self.write(path, content)

    def errors(self) -> list[str]:
        """Run the check without its progress output."""
        with contextlib.redirect_stdout(io.StringIO()):
            return self.module.check(self.root)

    def errors_after(self, path: str, old: str, new: str, job: str = "") -> list[str]:
        """Run the check with the first match after the start of a job replaced."""
        text = self.files[path]
        start = text.index(f"\n  {job}:\n") if job else 0
        assert old in text[start:]
        self.write(path, text[:start] + text[start:].replace(old, new, 1))
        errors = self.errors()
        self.write(path, text)
        return errors

    def test_accepts_matching_files(self) -> None:
        """The committed workflows agree with platforms.toml."""
        assert self.errors() == []

    def test_reports_each_disagreement(self) -> None:
        """Changing one place fails the check and names that place."""
        publish, released = self.module.WORKFLOW, self.module.RELEASED_WORKFLOW
        for path, job, old, new, expected in (
            (self.module.CONFIG, "", ', "x86_64-pc-windows-msvc"', "", "[go_native] targets"),
            (self.module.CONFIG, "", "-go-ffi-", "-go-", "[go_native] name"),
            (self.module.INSTALLER, "", "-go-ffi-", "-go-", "name"),
            (self.module.INSTALLER, "", '\t"macos-arm64",\n', "", "platforms"),
            (self.module.BINDING, "", "macos-arm64", "macos-x86_64", "link flags"),
            (self.module.SETUP, "", "filepath.ToSlash(cacheDir)", "cacheDir", "writes slashes"),
            (self.module.MATRIX, "", ', "spikard-go-ffi-{version}-{native}.tar.gz.sha256"', "", "assets"),
            (publish, "build-go-ffi", "platform: macos-arm64", "platform: macos", "build-go-ffi matrix"),
            (publish, "build-go-ffi", "archive-name: spikard-go-ffi-", "archive-name: spikard-go-v", "archive name"),
            (publish, "build-go-ffi", "            dist/go/*.tar.gz.sha256\n", "", "macos-arm64.tar.gz.sha256"),
            (
                publish,
                "build-go-ffi",
                "        run: python3",
                "        run: |\n          # python3",
                "before the upload",
            ),
            (publish, "build-go-ffi", "'-windows-'", "'-darwin'", "before the upload"),
            (publish, "build-go-ffi", "go/import_library.py", "go/other.py", "before the upload"),
            (publish, "test-go-setup", "target: aarch64-apple-darwin", "target: other", "test-go-setup matrix"),
            (publish, "test-go-setup", "native_setup.py staged", "native_setup.py checksum", "runs cmd/setup"),
            (publish, "", "\n  test-go-setup:\n", "\n  other:\n", "test-go-setup"),
            (released, "link-go", "platform: windows-x86_64", "platform: windows", "link-go matrix"),
            (released, "link-go", "native_setup.py released", "native_setup.py staged", "runs cmd/setup"),
        ):
            with self.subTest(path=path, new=new, expected=expected):
                errors = self.errors_after(path, old, new, job)
                assert errors
                assert all(path in error for error in errors) or path == self.module.MATRIX, errors
                assert any(expected in error for error in errors), errors

    def test_rejects_a_checksum_written_after_the_upload(self) -> None:
        """A checksum file created after the upload step is not in the artifact."""
        path = self.module.WORKFLOW
        text = self.files[path]
        start = text.index("      - name: Write the checksum file that cmd/setup requires\n")
        upload = text.index("      - uses: actions/upload-artifact@", start)
        end = text.index("\n  test-go-setup:", upload)
        self.write(path, text[:start] + text[upload:end] + text[start:upload] + text[end:])

        errors = self.errors()

        assert len(errors) == 1, errors
        assert "steps before the upload: found ['import library']" in errors[0], errors

    def test_rejects_a_checksum_that_is_written_but_not_uploaded(self) -> None:
        """The artifact path must cover the checksum file of every archive, and a comment does not."""
        old = "            dist/go/*.tar.gz.sha256\n"
        for new in ("", "            # dist/go/*.tar.gz.sha256\n"):
            with self.subTest(new=new):
                errors = self.errors_after(self.module.WORKFLOW, old, new, "build-go-ffi")
                assert len(errors) == 4, errors
                assert all("build-go-ffi uploads" in error and ".sha256: found False" in error for error in errors)

    def test_rejects_an_empty_config(self) -> None:
        """No configured targets is an error, not a pass."""
        self.write(self.module.CONFIG, "")

        errors = self.errors()

        assert len(errors) == 2, errors
        assert all("[go_native]" in error for error in errors), errors

    def test_labels_match_alef(self) -> None:
        """The names in platforms.toml equal alef's RustTarget::platform_for(Language::Go)."""
        targets = self.module.platforms.load(ROOT).bindings["go"].targets
        assert {target.triple: target.names["native"] for target in targets} == {
            "aarch64-apple-darwin": "macos-arm64",
            "aarch64-unknown-linux-gnu": "linux-aarch64",
            "x86_64-pc-windows-msvc": "windows-x86_64",
            "x86_64-unknown-linux-gnu": "linux-x86_64",
        }

    def test_checks_the_other_files_when_one_is_missing(self) -> None:
        """A missing installer must not hide a workflow mismatch."""
        (self.root / self.module.INSTALLER).unlink()

        errors = self.errors_after(self.module.WORKFLOW, "archive-name: spikard-go-ffi-", "archive-name: spikard-go-v")

        assert len(errors) == 2, errors
        assert errors[0] == "packages/go/cmd/setup/native_assets.go does not exist"
        assert "archive name" in errors[1], errors


class ModuleTagTests(unittest.TestCase):
    """The release workflow creates one kind of module tag."""

    def test_the_only_tag_the_release_creates_is_the_module_tag(self) -> None:
        """Go reads packages/go/vX.Y.Z only."""
        text = "\n".join(
            file.read_text(encoding="utf-8") for file in sorted((ROOT / ".github/workflows").glob("*.y*ml"))
        )
        assert re.findall(r"\S*refs/tags/\S*", text) == ['"refs/tags/packages/go/v$VERSION"']


FAKE_GO = """\
import hashlib, os, pathlib, sys, urllib.request
command = " ".join(sys.argv[1:])
base = os.environ.get("SPIKARD_GO_NATIVE_BASE_URL")
with open(os.environ["GO_LOG"], "a") as log:
    log.write(f"{command} base={'set' if base else 'unset'}\\n")
mode = os.environ.get("GO_MODE", "")
if sys.argv[1] == "run" and base and mode != "offline":
    body, sidecar = (urllib.request.urlopen(f"{base}/lib.tar.gz{end}").read() for end in ("", ".sha256"))
    if mode != "trusting" and hashlib.sha256(body).hexdigest() != sidecar.decode().split()[0]:
        if mode == "untidy":
            pathlib.Path("shim.go").write_text("")
        sys.exit("Error: checksum mismatch")
if sys.argv[1] == "build":
    program = pathlib.Path(sys.argv[3])
    program.write_text("#!/bin/sh\\necho " + os.environ.get("GO_PRINTS", "created and closed an App"))
    program.chmod(0o755)
"""


@unittest.skipIf(os.name == "nt", "the stub of the go command is a POSIX script")
class NativeSetupTests(CheckCase):
    """Run native_setup.py with a stub in place of the go command."""

    def setUp(self) -> None:
        """Stage one archive with the checksum file that the script writes."""
        super().setUp()
        self.write("go.py", FAKE_GO)
        self.write("bin/go", f'#!/bin/sh\nexec "{sys.executable}" "{self.root}/go.py" "$@"\n')
        (self.root / "bin/go").chmod(0o755)
        self.write("staged/lib.tar.gz", "an archive")
        assert self.run_script("checksum", str(self.root / "staged/lib.tar.gz")).returncode == 0

    def run_script(self, *arguments: str, **environment: str) -> subprocess.CompletedProcess[str]:
        """Run one command of the script."""
        variables = {
            **os.environ,
            "PATH": f"{self.root}/bin{os.pathsep}{os.environ['PATH']}",
            "GO_LOG": str(self.root / "log"),
            **environment,
        }
        command = [sys.executable, str(ROOT / "scripts/ci/go/native_setup.py"), *arguments]
        return subprocess.run(command, capture_output=True, text=True, check=False, env=variables)

    def test_the_checksum_file_has_the_format_of_sha256sum(self) -> None:
        """The digest comes first, as cmd/setup reads it."""
        digest = hashlib.sha256(b"an archive").hexdigest()
        text = (self.root / "staged/lib.tar.gz.sha256").read_text(encoding="utf-8")
        assert text == f"{digest}  lib.tar.gz\n"

    def test_installs_the_staged_archive_and_refuses_a_corrupted_one(self) -> None:
        """Both downloads come from the staged directory."""
        result = self.run_script("staged", str(self.root / "staged"))
        assert result.returncode == 0, result.stderr
        assert result.stdout.count("cmd/setup requested lib.tar.gz, lib.tar.gz.sha256") == 2, result.stdout
        assert "refused a corrupted one" in result.stdout

    def test_each_way_to_fail(self) -> None:
        """A pass needs the download, the refusal and the output of the linked program."""
        for environment, message in (
            ({"GO_MODE": "offline"}, "did not download an archive"),
            ({"GO_MODE": "trusting"}, "accepted a corrupted archive"),
            ({"GO_MODE": "untidy"}, "wrote a file although"),
            ({"GO_PRINTS": "nothing"}, "the program did not print"),
        ):
            with self.subTest(environment=environment):
                result = self.run_script("staged", str(self.root / "staged"), **environment)
                assert result.returncode == 1
                assert message in result.stderr, result.stderr

    def test_an_empty_directory_fails(self) -> None:
        """No archive is not a pass."""
        (self.root / "empty").mkdir()
        assert self.run_script("staged", str(self.root / "empty")).returncode == 1

    def test_a_release_is_read_from_the_proxy_and_github(self) -> None:
        """The module has the version of its tier, and an override of the download address is ignored."""
        module = load("native_setup")
        variables = {
            "PATH": f"{self.root}/bin{os.pathsep}{os.environ['PATH']}",
            "GO_LOG": str(self.root / "log"),
            module.BASE_URL: "http://127.0.0.1:9",
        }
        tiers = dict.fromkeys(tier_versions.LANGUAGES, 2)
        with (
            mock.patch.dict(os.environ, variables),
            mock.patch.object(tier_versions, "tiers", return_value=tiers),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(io.StringIO()) as errors,
        ):
            assert module.main(["released", "1.2.3"]) == 0, errors.getvalue()
            assert module.main(["released", "latest"]) == 1
        log = (self.root / "log").read_text(encoding="utf-8").splitlines()
        assert log[0] == f"get {MODULE}@v1.2.3-rc.100 base=unset"
        assert log[1] == f"run {MODULE}/cmd/setup -force base=unset"
        assert len(log) == 3, log


def build_dll(names: list[str], machine: int = 0x8664) -> bytes:
    """A 64-bit DLL with one section that holds only the export table."""
    base = 0x1000
    addresses, text = [], b""
    for name in names:
        addresses.append(base + 40 + 4 * len(names) + len(text))
        text += name.encode() + b"\0"
    table = struct.pack("<10I", 0, 0, 0, 0, 1, len(names), len(names), 0, base + 40, 0)
    section = table + struct.pack(f"<{len(names)}I", *addresses) + text
    optional = struct.pack("<H110xII", 0x20B, base, len(section))
    coff = struct.pack("<4sHH12xHH", b"PE\0\0", machine, 1, len(optional), 0)
    row = struct.pack("<8s4I16x", b".edata", len(section), base, len(section), 0x200)
    headers = b"MZ".ljust(0x3C, b"\0") + struct.pack("<I", 0x40) + coff + optional + row
    return headers.ljust(0x200, b"\0") + section


FAKE_DLLTOOL = """\
#!/bin/sh
echo "$@" >"$DLLTOOL_LOG"
cat exports.def >>"$DLLTOOL_LOG"
[ -n "$DLLTOOL_SILENT" ] || echo "an import library" >import.a
"""


@unittest.skipIf(os.name == "nt", "the stub of dlltool is a POSIX script")
class ImportLibraryTests(CheckCase):
    """Run import_library.py with a stub in place of dlltool."""

    def setUp(self) -> None:
        """Write an archive like the one of the build-go-ffi action."""
        super().setUp()
        self.write("bin/dlltool", FAKE_DLLTOOL)
        (self.root / "bin/dlltool").chmod(0o755)
        self.archive = self.root / "lib.tar.gz"

    def pack(self, files: dict[str, bytes]) -> None:
        """Write the archive with one directory."""
        with tarfile.open(self.archive, "w:gz") as archive:
            directory = tarfile.TarInfo("staging")
            directory.type = tarfile.DIRTYPE
            archive.addfile(directory)
            for name, data in files.items():
                member = tarfile.TarInfo(f"staging/{name}")
                member.size = len(data)
                archive.addfile(member, io.BytesIO(data))

    def run_script(self, **environment: str) -> subprocess.CompletedProcess[str]:
        """Add the import library to the archive."""
        variables = {
            **os.environ,
            "PATH": f"{self.root}/bin{os.pathsep}{os.environ['PATH']}",
            "DLLTOOL_LOG": str(self.root / "log"),
            **environment,
        }
        command = [sys.executable, str(ROOT / "scripts/ci/go/import_library.py"), str(self.archive)]
        return subprocess.run(command, capture_output=True, text=True, check=False, env=variables)

    def test_adds_the_library_and_keeps_the_other_files(self) -> None:
        """MinGW finds lib<name>.dll.a before <name>.lib."""
        files = {"spikard_ffi.dll": build_dll(["spikard_app_new", "spikard_free"]), "spikard_ffi.lib": b"static"}
        self.pack(files)

        result = self.run_script()

        assert result.returncode == 0, result.stderr
        with tarfile.open(self.archive, "r:gz") as archive:
            assert archive.getmember("staging").isdir()
            found = {file.name: archive.extractfile(file).read() for file in archive.getmembers() if file.isfile()}
        expected = {**files, "libspikard_ffi.dll.a": b"an import library\n"}
        assert found == {f"staging/{name}": data for name, data in expected.items()}
        assert (self.root / "log").read_text(encoding="utf-8").splitlines() == [
            "-m i386:x86-64 -D spikard_ffi.dll -d exports.def -l import.a",
            'LIBRARY "spikard_ffi.dll"',
            "EXPORTS",
            "  spikard_app_new",
            "  spikard_free",
        ]
        assert "already holds staging/libspikard_ffi.dll.a" in self.run_script().stderr

    def test_each_way_to_fail(self) -> None:
        """A failure leaves the archive as it was."""
        dll = build_dll(["spikard_free"])
        for files, environment, message in (
            ({"libspikard_ffi.so": b"elf"}, {}, "must hold one .dll file"),
            ({"a.dll": dll, "b.dll": dll}, {}, "must hold one .dll file"),
            ({"a.dll": b"text"}, {}, "not a 64-bit DLL"),
            ({"a.dll": build_dll(["f"], machine=0x14C)}, {}, "unknown machine 0x14c"),
            ({"a.dll": build_dll([])}, {}, "exports no name"),
            ({"a.dll": dll}, {"DLLTOOL_SILENT": "1"}, "wrote no import library"),
        ):
            with self.subTest(message=message):
                self.pack(files)
                before = self.archive.read_bytes()
                result = self.run_script(**environment)
                assert result.returncode == 1
                assert message in result.stderr, result.stderr
                assert self.archive.read_bytes() == before


if __name__ == "__main__":
    unittest.main()
