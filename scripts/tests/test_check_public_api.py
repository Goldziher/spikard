"""Tests for the public API snapshots, their rules and the semver check."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import check_public_api as gate  # noqa: E402

RESULT = "core::result::Result"
STRING = "alloc::string::String"
GOOD_LINE = "pub fn krate::App::len(&self) -> usize"
AXUM_LINE = "pub fn krate::App::into_router(self) -> axum::routing::Router"
AXUM_ENTRY = "fn krate::App::into_router => axum::routing::Router"

# Answers as cargo, cargo-public-api and cargo-semver-checks do, from the files the test wrote next to it. ~keep
FAKE_CARGO = """#!{python}
import json, os, pathlib, sys
here, arguments = pathlib.Path(__file__).parent, sys.argv[1:]
if arguments == ["public-api", "--version"]:
    print("cargo-public-api", (here / "version").read_text())
elif arguments[0] == "rustdoc":
    crate = arguments[arguments.index("--package") + 1].replace("-", "_")
    assert os.environ["RUSTC_BOOTSTRAP"] == crate
    directory = pathlib.Path(arguments[arguments.index("--target-dir") + 1]) / "doc"
    directory.mkdir(parents=True, exist_ok=True)
    features = "all" if "--all-features" in arguments else "default"
    document = {{"root": 0, "paths": {{}}, "index": {{"0": {{"crate_id": 0, "name": crate, "inner": {{}}}}}}}}
    exports = json.loads((here / "exports").read_text())
    document["index"].update(exports["index"])
    document["index"]["0"]["inner"] = {{"module": {{"items": [int(key) for key in exports["index"]]}}}}
    document["paths"] = exports["paths"]
    document["listing"] = (here / features).read_text().replace("krate", crate)
    (directory / (crate + ".json")).write_text(json.dumps(document))
elif arguments[0] == "public-api":
    assert "--omit=blanket-impls,auto-trait-impls" in arguments
    print(json.loads(pathlib.Path(arguments[-1]).read_text())["listing"])
elif arguments[0] == "semver-checks":
    assert "--release-type=minor" in arguments
    packages = [argument for argument in arguments if argument.startswith("--package=")]
    assert packages == ["--package=spikard", "--package=spikard-core", "--package=spikard-http"]
    print((here / "semver").read_text())
    raise SystemExit(int((here / "status").read_text()))
"""


def semver_output(checks: int, baseline: str = "0.17.2", current: str = "0.18.0") -> str:
    """The lines cargo-semver-checks prints for the three crates."""
    return "".join(
        f"    Checking {crate} v{baseline} -> v{current} (assume minor change)\n"
        f"     Checked [   0.052s] {checks} checks: {checks} pass, 90 skip\n"
        for crate in gate.CRATES
    )


class Repository:
    """A small repository with the three crates and a fake cargo."""

    def __init__(self, directory: str) -> None:
        self.root = Path(directory) / "repo"
        self.bin = Path(directory) / "bin"
        self.bin.mkdir()
        cargo = self.bin / "cargo"
        cargo.write_text(FAKE_CARGO.format(python=sys.executable), encoding="utf-8")
        cargo.chmod(0o755)
        self.answer(version=gate.PUBLIC_API_VERSION, default=GOOD_LINE, all=GOOD_LINE, semver="", status="0")
        self.answer(exports=json.dumps({"index": {}, "paths": {}}))
        self.write("Cargo.toml", '[workspace.package]\nversion = "0.18.0"\n')
        for crate in gate.CRATES:
            self.write(f"crates/{crate}/Cargo.toml", f'[package]\nname = "{crate}"\n')
            self.write(f"crates/{crate}/src/lib.rs", "pub struct App;\n")
            self.commit_api(crate, GOOD_LINE)

    def answer(self, **answers: str) -> None:
        """Set what the fake cargo prints."""
        for name, text in answers.items():
            (self.bin / name).write_text(text, encoding="utf-8")

    def write(self, path: str, text: str) -> None:
        """Write a file of the repository."""
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")

    def commit_api(
        self, crate: str, default: str, everything: str | None = None, baseline: str = "", exhaustive: str = ""
    ) -> None:
        """Write the snapshots and the baselines of a crate."""
        directory = f"crates/{crate}/tests/public-api"
        library = crate.replace("-", "_")
        for name, text in (("default.txt", default), ("all.txt", default if everything is None else everything)):
            self.write(f"{directory}/{name}", text.replace("krate", library) + "\n")
        self.write(
            f"{directory}/{gate.FOREIGN_PATHS.name}", gate.FOREIGN_PATHS.header + baseline.replace("krate", library)
        )
        self.write(f"{directory}/{gate.EXHAUSTIVE.name}", gate.EXHAUSTIVE.header + exhaustive.replace("krate", library))

    def baseline(self, crate: str) -> list[str]:
        """The entries in the baseline of a crate."""
        return gate.read_lines(self.root / f"crates/{crate}/tests/public-api/{gate.FOREIGN_PATHS.name}")

    def git(self, *arguments: str) -> None:
        """Run git in the repository, without the configuration of the machine."""
        identity = ("-c", "user.name=test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false")
        command = ["git", "-C", str(self.root), *identity, *arguments]
        subprocess.run(command, check=True, capture_output=True)

    def run(self, *arguments: str) -> subprocess.CompletedProcess[str]:
        """Run the script on this repository."""
        command = [sys.executable, str(ROOT / "scripts/check_public_api.py"), "--root", str(self.root), *arguments]
        environment = {**os.environ, "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}"}
        return subprocess.run(command, capture_output=True, text=True, check=False, env=environment)


class RepositoryTestCase(unittest.TestCase):
    """Give each test its own repository."""

    def setUp(self) -> None:
        """Create the repository in a temporary directory."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.repository = Repository(directory.name)


class CheckTests(RepositoryTestCase):
    """Apply the rules to committed snapshots and to a build."""

    def test_accepts_a_clean_api_and_prints_the_counts(self) -> None:
        """A clean API passes, and the output says what was examined."""
        result = self.repository.run("check")
        assert (result.returncode, result.stderr) == (0, "")
        assert "spikard-core: examined 1 items with default features, 1 items with all features" in result.stdout
        assert "checked 3 crates, 0 errors" in result.stdout

    def test_rejects_a_new_foreign_type(self) -> None:
        """A public function that returns axum::Router fails, also when only a build with all features has it."""
        for default in (f"{GOOD_LINE}\n{AXUM_LINE}", GOOD_LINE):
            with self.subTest(default=default):
                self.repository.commit_api("spikard", default, f"{GOOD_LINE}\n{AXUM_LINE}")
                result = self.repository.run("check", "--no-build")
                assert result.returncode == 1
                assert "spikard: foreign-path: new foreign type in the public API: " in result.stderr
                assert AXUM_ENTRY.replace("krate", "spikard") in result.stderr

    def test_accepts_a_known_foreign_type(self) -> None:
        """An entry in the baseline does not fail."""
        self.repository.commit_api("spikard", AXUM_LINE, baseline=f"{AXUM_ENTRY}\n")
        result = self.repository.run("check", "--no-build")
        assert (result.returncode, result.stderr) == (0, "")
        assert "1 known foreign types" in result.stdout

    def test_rejects_a_fixed_entry_that_stays_in_the_baseline(self) -> None:
        """The baseline must shrink with the API."""
        self.repository.commit_api("spikard", GOOD_LINE, baseline=f"{AXUM_ENTRY}\n")
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert f"fixed entry still in {gate.FOREIGN_PATHS.name}" in result.stderr

    def test_rejects_a_baseline_that_grew_since_the_base_commit(self) -> None:
        """An entry added by hand passes the comparison with the API, but not the one with the base commit."""
        self.repository.git("init", "--quiet")
        self.repository.git("add", ".")
        self.repository.git("commit", "--quiet", "--no-verify", "--message", "base")
        assert self.repository.run("check", "--no-build", "--base", "HEAD").returncode == 0
        self.repository.commit_api("spikard", AXUM_LINE, baseline=f"{AXUM_ENTRY}\n")
        assert self.repository.run("check", "--no-build").returncode == 0
        result = self.repository.run("check", "--no-build", "--base", "HEAD")
        assert result.returncode == 1
        assert f"{gate.FOREIGN_PATHS.name} grew since HEAD: {AXUM_ENTRY.replace('krate', 'spikard')}" in result.stderr

    def test_rejects_a_public_type_that_can_be_built_or_matched_exhaustively(self) -> None:
        """A new struct or enum without #[non_exhaustive] fails; one with it, or in the baseline, does not."""
        for kind in ("struct", "enum"):
            with self.subTest(kind=kind):
                self.repository.commit_api("spikard", f"pub {kind} krate::Config")
                result = self.repository.run("check", "--no-build")
                assert result.returncode == 1
                assert f"new public type without #[non_exhaustive]: {kind} spikard::Config" in result.stderr
                for line, entries in (
                    (f"#[non_exhaustive] pub {kind} krate::Config", ""),
                    (f"pub {kind} krate::Config", f"{kind} krate::Config\n"),
                ):
                    self.repository.commit_api("spikard", line, exhaustive=entries)
                    result = self.repository.run("check", "--no-build")
                    assert (result.returncode, result.stderr) == (0, "")

    def test_rejects_an_exhaustive_entry_that_no_longer_applies(self) -> None:
        """The baseline of exhaustive types must shrink with the API."""
        line = "#[non_exhaustive] pub struct krate::Config"
        self.repository.commit_api("spikard", line, exhaustive="struct krate::Config\n")
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert f"fixed entry still in {gate.EXHAUSTIVE.name}" in result.stderr

    def test_accepts_a_first_baseline_but_not_an_unknown_base(self) -> None:
        """A base commit without a baseline has nothing to compare; a base that does not exist is an error."""
        self.repository.git("init", "--quiet")
        self.repository.git("add", "Cargo.toml")
        self.repository.git("commit", "--quiet", "--no-verify", "--message", "base")
        assert self.repository.run("check", "--no-build", "--base", "HEAD").returncode == 0
        assert self.repository.run("check", "--no-build", "--base", "absent").returncode == 1

    def test_rejects_empty_and_missing_input(self) -> None:
        """Nothing examined is a failure, not a pass."""
        self.repository.commit_api("spikard", "")
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert "spikard: the default snapshot has no items" in result.stderr
        assert "spikard: the all snapshot has no items" in result.stderr
        self.repository.commit_api("spikard", GOOD_LINE)
        (self.repository.root / "crates/spikard/src/lib.rs").unlink()
        assert "spikard: no source file found" in self.repository.run("check", "--no-build").stderr
        (self.repository.root / "crates/spikard/tests/public-api/all.txt").unlink()
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert "all.txt does not exist" in result.stderr

    def test_reports_the_other_rules_without_failing(self) -> None:
        """The rules that are not enforced print their findings."""
        string_error = f"pub fn krate::App::run() -> {RESULT}<(), {STRING}>"
        untracked = "pub use krate::SchemaConfig = spikard_graphql::schema::SchemaConfig"
        everything = f"{GOOD_LINE}\n{untracked}"
        self.repository.commit_api("spikard", GOOD_LINE, everything)
        self.repository.write("crates/spikard/src/lib.rs", "#[doc(hidden)]\npub struct App;\n")
        result = self.repository.run("check", "--no-build")
        assert (result.returncode, result.stderr) == (0, "")
        for rule in ("doc-hidden", "untracked-crate"):
            assert f"  {rule} (report only): 1 found" in result.stdout
        assert "    crates/spikard/src/lib.rs:1\n" in result.stdout

    def test_rejects_an_error_that_is_a_string(self) -> None:
        """A public error is a type, not its message."""
        string_error = f"pub fn krate::App::run() -> {RESULT}<(), {STRING}>"
        self.repository.commit_api("spikard", f"{GOOD_LINE}\n{string_error}")
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert "  string-error (enforced): 1 found" in result.stdout
        assert "string-error" in result.stderr

    def test_rejects_an_item_that_all_features_remove(self) -> None:
        """A Cargo feature may add items, but not remove or change one."""
        before, after = (f"pub fn krate::App::run({arguments})" for arguments in ("u8", "u8, u8"))
        self.repository.commit_api("spikard", f"{GOOD_LINE}\n{before}", f"{GOOD_LINE}\n{after}")
        result = self.repository.run("check", "--no-build")
        assert result.returncode == 1
        assert "  feature-superset (enforced): 1 found" in result.stdout
        assert "feature-superset" in result.stderr
        self.repository.commit_api("spikard", GOOD_LINE, f"{GOOD_LINE}\n{after}")
        assert self.repository.run("check", "--no-build").returncode == 0

    def test_rejects_a_snapshot_that_differs_from_the_build(self) -> None:
        """A change to the public API needs a new snapshot."""
        self.repository.answer(default=f"{GOOD_LINE}\npub fn krate::App::added()")
        result = self.repository.run("check")
        assert result.returncode == 1
        assert "crates/spikard/tests/public-api/default.txt is out of date" in result.stderr
        assert "\n+pub fn spikard::App::added()\n" in result.stderr

    def test_requires_the_pinned_cargo_public_api(self) -> None:
        """Another version of the tool can print the same API differently."""
        self.repository.answer(version="0.1.0")
        result = self.repository.run("check")
        assert result.returncode == 1
        assert gate.PUBLIC_API_INSTALL in result.stderr


class SnapshotTests(RepositoryTestCase):
    """Write the snapshots."""

    def test_writes_what_check_accepts(self) -> None:
        """The first snapshot takes the current foreign types as the baseline."""
        self.repository.answer(default=AXUM_LINE, all=AXUM_LINE)
        for crate in gate.CRATES:
            for file in (self.repository.root / f"crates/{crate}/tests/public-api").iterdir():
                file.unlink()
        assert self.repository.run("snapshot").returncode == 0
        assert self.repository.baseline("spikard-http") == [AXUM_ENTRY.replace("krate", "spikard_http")]
        assert self.repository.run("check").returncode == 0

    def test_records_the_source_of_a_re_export(self) -> None:
        """A re-export of a foreign type gets its source from the rustdoc JSON, and an entry in the baseline."""
        use = {"source": "axum::body::Body", "name": "Body", "id": 9, "is_glob": False}
        exports = {
            "index": {"1": {"crate_id": 0, "name": None, "inner": {"use": use}}},
            "paths": {"9": {"crate_id": 5, "path": ["axum_core", "body", "Body"]}},
        }
        self.repository.answer(default="pub use krate::Body", exports=json.dumps(exports))
        directory = self.repository.root / "crates/spikard/tests/public-api"
        assert self.repository.run("snapshot").returncode == 1
        (directory / gate.FOREIGN_PATHS.name).unlink()
        self.repository.run("snapshot")
        assert gate.read_lines(directory / "default.txt") == ["pub use spikard::Body = axum_core::body::Body"]
        assert self.repository.baseline("spikard") == ["use spikard::Body => axum_core::body::Body"]

    def test_removes_fixed_entries_and_adds_none(self) -> None:
        """An update shrinks the baseline, and fails on a new foreign type."""
        for crate in gate.CRATES:
            self.repository.commit_api(crate, GOOD_LINE, baseline="fn krate::old => axum::routing::Router\n")
        self.repository.answer(default=AXUM_LINE, all=AXUM_LINE)
        result = self.repository.run("snapshot")
        assert result.returncode == 1
        assert "wrote 3 crates, 3 new violations" in result.stdout
        assert self.repository.baseline("spikard") == []

    def test_builds_all_features_only_when_the_crate_has_features(self) -> None:
        """A crate without features has one API."""
        self.repository.answer(all=f"{GOOD_LINE}\npub fn krate::extra()")
        self.repository.write("crates/spikard/Cargo.toml", "[features]\ndefault = []\nextra = []\n")
        assert self.repository.run("snapshot").returncode == 0
        for crate, items in (("spikard", 2), ("spikard-core", 1)):
            path = self.repository.root / f"crates/{crate}/tests/public-api/all.txt"
            assert len(gate.read_lines(path)) == items

    def test_rejects_a_build_without_items(self) -> None:
        """An empty listing does not replace a snapshot."""
        self.repository.answer(default="")
        result = self.repository.run("snapshot")
        assert result.returncode == 1
        assert "spikard has no public items" in result.stderr
        assert self.repository.run("check", "--no-build").returncode == 0


class SemverTests(RepositoryTestCase):
    """Judge the result of cargo-semver-checks."""

    def test_accepts_a_compatible_api(self) -> None:
        """The output gives the number of crates and checks."""
        self.repository.answer(semver=semver_output(160))
        result = self.repository.run("semver")
        assert (result.returncode, result.stderr) == (0, "")
        assert "checked 3 crates with 480 semver checks, 0 errors" in result.stdout

    def test_breaking_changes_need_the_label_before_1_0(self) -> None:
        """The label lets a breaking change through while the version stays below 1.0."""
        self.repository.answer(semver=semver_output(160), status=str(gate.SEMVER_VIOLATION))
        assert "add the breaking-change label" in self.repository.run("semver").stderr
        assert self.repository.run("semver").returncode == 1
        assert self.repository.run("semver", "--allow-breaking").returncode == 0

    def test_breaking_changes_need_a_new_major_version_from_1_0(self) -> None:
        """A new major version needs no label, and the label does not replace one."""
        cases = {("0.18.0", "1.0.0"): 0, ("1.4.0", "2.0.0"): 0, ("1.0.0", "1.1.0"): 1, ("1.0.0", "1.0.0"): 1}
        for (baseline, current), expected in cases.items():
            self.repository.answer(semver=semver_output(160, baseline, current), status=str(gate.SEMVER_VIOLATION))
            for label in ((), ("--allow-breaking",)):
                with self.subTest(baseline=baseline, current=current, label=label):
                    result = self.repository.run("semver", *label)
                    assert result.returncode == expected
                    assert ("they need a new major version" in result.stderr) == bool(expected)

    def test_a_new_major_version_still_needs_the_checks(self) -> None:
        """A run without checks fails, also when the version allows breaking changes."""
        self.repository.answer(semver=semver_output(0, "0.18.0", "1.0.0"), status=str(gate.SEMVER_VIOLATION))
        result = self.repository.run("semver")
        assert result.returncode == 1
        assert "ran no check on spikard, spikard-core, spikard-http" in result.stderr

    def test_rejects_a_run_that_checked_nothing(self) -> None:
        """No crates, crates without a check, and a tool failure all fail, whatever the label says."""
        for output, status in (("", 0), (semver_output(0), 0), (semver_output(160), 101)):
            with self.subTest(status=status, output=output):
                self.repository.answer(semver=output, status=str(status))
                assert self.repository.run("semver", "--allow-breaking").returncode == 1


class LineTests(unittest.TestCase):
    """Read single lines of cargo-public-api output."""

    def test_names_items_without_their_signature(self) -> None:
        """An edit to a signature keeps the entry in the baseline."""
        names = {
            "pub async fn a::B<T>::c<F: Fn(u8) -> u8>(&self, axum::X) -> u8 where F: Send": "fn a::B::c",
            "#[non_exhaustive] pub struct a::B<T>": "struct a::B",
            "pub a::B::field: axum::X": "item a::B::field",
            "pub a::E::Variant(axum::X)": "item a::E::Variant",
            "pub type a::B::Error = axum::X": "type a::B::Error",
            "pub use a::Body = axum_core::body::Body": "use a::Body",
            "pub unsafe c fn a::c_abi(x: axum::X)": "fn a::c_abi",
            'pub "efiapi" fn a::efi_abi(x: axum::X)': "fn a::efi_abi",
            'pub unsafe extern "C" fn a::extern_abi(x: axum::X)': "fn a::extern_abi",
            "impl<T> axum::X for a::B<T> where T: Send": "impl<T> axum::X for a::B<T>",
        }
        assert {line: gate.item_name(line) for line in names} == names

    def test_finds_only_foreign_crates(self) -> None:
        """Generic parameters, primitives, allowed crates and Spikard crates are not foreign."""
        lines = {
            "pub fn spikard::a<T>(T::Item, <T as core::ops::Add>::Output, http::Method) -> spikard_http::B": set(),
            "pub fn str::call(&self) -> serde_json::value::Value": set(),
            "impl serde_core::ser::Serialize for spikard::B": set(),
            "pub use spikard::<<super::*>>": set(),
            "pub use spikard::<<axum::*>>": {"axum::*"},
            "pub spikard::B::c: alloc::sync::Arc<(dyn tonic::C + 'static)>": {"tonic::C"},
        }
        assert {line: gate.foreign_paths(line) for line in lines} == lines

    def test_finds_items_of_spikard_crates_without_a_snapshot(self) -> None:
        """A change to such an item would not show in any snapshot."""
        untracked = ["pub fn spikard::a(&spikard_graphql::B)", "pub use spikard::<<spikard_graphql::*>>"]
        tracked = ["pub fn spikard::a(spikard_http::B) -> spikard_core::C", "pub use spikard::Body = axum::Body"]
        assert gate.untracked_items({"default": untracked + tracked, "all": tracked}) == untracked

    def test_finds_string_errors(self) -> None:
        """Only the error side of a Result counts."""
        bad = [
            f"pub fn a::nested() -> core::option::Option<{RESULT}<(u8, u8), {STRING}>>",
            f"pub fn a::plain() -> {RESULT}<{STRING}, {STRING}>",
            f"pub type a::B::Err = {STRING}",
        ]
        good = [
            f"pub fn a::ok() -> {RESULT}<{STRING}, a::Error>",
            f"pub fn a::callback(impl Fn({RESULT}<u8, a::Error>) -> {STRING})",
            f"pub a::B::Error: {STRING}",
        ]
        assert gate.string_errors({"default": bad + good, "all": bad}) == sorted(bad)

    def test_finds_hidden_items_outside_private_modules(self) -> None:
        """Comments, strings and `__private` modules do not count."""
        source = """// #[doc(hidden)]
/* #[doc(hidden)] */
const A: &str = "#[doc(hidden)] {";
const B: char = '{';
#[doc(hidden)]
pub mod __private { #[doc(hidden)] pub fn a<'a>() {} mod inner { #[doc(hidden)] pub fn b() {} } }
#[cfg_attr(docsrs, doc(hidden))]
pub fn c() {}
"""
        assert gate.hidden_lines(source) == [7]

    def test_names_the_source_of_a_re_export(self) -> None:
        """cargo-public-api prints a re-export of another crate without its source."""
        body = {"source": "axum::body::Body", "name": "Body", "id": 9, "is_glob": False}
        local = {"source": "crate::app::App", "name": "App", "id": 3, "is_glob": False}
        document = {
            "root": 0,
            "index": {
                "0": {"crate_id": 0, "name": "spikard", "inner": {"module": {"items": [1, 2]}}},
                "1": {"crate_id": 0, "name": None, "inner": {"use": body}},
                "2": {"crate_id": 0, "name": None, "inner": {"use": local}},
                "3": {"crate_id": 0, "name": "App", "inner": {"struct": {}}},
            },
            "paths": {"9": {"crate_id": 5, "path": ["axum_core", "body", "Body"]}},
        }
        exports = gate.re_exports(json.loads(json.dumps(document)))
        assert exports == {"pub use spikard::Body": "axum_core::body::Body"}
        line = "pub use spikard::Body = axum_core::body::Body"
        assert gate.with_sources(["pub mod spikard", "pub use spikard::Body"], exports) == ["pub mod spikard", line]
        assert gate.with_sources(["pub mod spikard"], exports) == ["pub mod spikard", line]
        assert gate.foreign_entries({"default": [line]}) == {"use spikard::Body => axum_core::body::Body"}

    def test_names_re_exports_in_modules_and_of_whole_crates(self) -> None:
        """A nested item has its full path; a glob shows its source already, and a primitive has none."""
        inner = {
            "0": {"module": {"items": [1, 2, 3]}},
            "1": {"module": {"items": [4, 5]}},
            "2": {"use": {"source": "axum::routing", "name": "routing", "id": 9, "is_glob": True}},
            "3": {"use": {"source": "core::primitive::u8", "name": "u8", "id": None, "is_glob": False}},
            "4": {"extern_crate": {"name": "axum", "rename": "web"}},
            "5": {"use": {"source": "tonic::Status", "name": "GrpcStatus", "id": 8, "is_glob": False}},
        }
        names = {"0": "spikard", "1": "nested"}
        index = {key: {"crate_id": 0, "name": names.get(key), "inner": value} for key, value in inner.items()}
        assert gate.re_exports({"root": 0, "index": index, "paths": {}}) == {
            "pub extern crate spikard::nested::web": "axum::*",
            "pub use spikard::nested::GrpcStatus": "tonic::Status",
        }


if __name__ == "__main__":
    unittest.main()
