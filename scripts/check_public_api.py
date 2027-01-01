#!/usr/bin/env python3
"""Check the public Rust API of spikard, spikard-core and spikard-http against ADR 0027.

Each crate has a snapshot of its public API in crates/<crate>/tests/public-api/, for the default features
(default.txt) and for all features (all.txt). The snapshot is the output of cargo-public-api without blanket and
auto trait impls. cargo-public-api does not say where a re-export comes from, so this script adds the source:
`pub use spikard::Body = axum_core::body::Body`.

Commands:

  snapshot   build the API and write the snapshots; remove fixed entries from the baselines
  check      build the API, compare it with the snapshots and apply the rules; --no-build applies only the rules
  semver     compare the crates with the last published release through cargo-semver-checks

Rules on the snapshots:

  foreign-path       no path from a crate outside ALLOWED_CRATES, except the entries in foreign-paths.baseline
  string-error       no `Result<_, String>` and no `String` as an associated error type
  doc-hidden         no #[doc(hidden)] outside a `__private` module; read from the source, not from the snapshot
  feature-superset   every default item exists with all features
  untracked-crate    no path from a Spikard crate outside CRATES, because no snapshot shows a change to such an item
  exhaustive         every public struct and enum is #[non_exhaustive], except the entries in exhaustive.baseline

Only the rules in ENFORCED fail the check; the others print what they find. A baseline can only shrink: a new
violation fails, and so does an entry that no longer applies. `check --base REF` also fails when the baseline has an
entry that it does not have at REF. Every command prints how much it examined and fails when that is nothing.
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import TYPE_CHECKING, NamedTuple

if TYPE_CHECKING:
    from collections.abc import Iterable, Iterator

ROOT = Path(__file__).resolve().parents[1]
CRATES = ("spikard", "spikard-core", "spikard-http")
FEATURE_SETS = ("default", "all")
# ADR 0027, plus the crates that define the traits behind unavoidable impls: serde_core holds serde's traits, and
# tower re-exports Service and Layer from tower_service and tower_layer. ~keep
ALLOWED_CRATES = frozenset(
    {
        "alloc",
        "bytes",
        "core",
        "http",
        "serde",
        "serde_core",
        "serde_json",
        "std",
        "tower",
        "tower_layer",
        "tower_service",
    }
)
RULES = ("foreign-path", "string-error", "doc-hidden", "feature-superset", "untracked-crate", "exhaustive")
ENFORCED = frozenset({"foreign-path", "string-error", "feature-superset", "exhaustive"})

PUBLIC_API_VERSION = "0.53.0"
PUBLIC_API_INSTALL = f"cargo install --locked cargo-public-api@{PUBLIC_API_VERSION}"
UPDATE_COMMAND = "mise run rust:api:snapshot"
SEMVER_VIOLATION = 100


class Baseline(NamedTuple):
    """A list of the violations of one rule that existed before the rule. It can only shrink."""

    name: str
    header: str
    violation: str


def baseline_header(subject: str) -> str:
    """Return the comment at the top of a baseline."""
    return (
        f"# {subject} This list can only shrink.\n"
        f"# `{UPDATE_COMMAND}` removes the entries that no longer apply; it never adds one.\n"
    )


FOREIGN_PATHS = Baseline(
    "foreign-paths.baseline",
    baseline_header("Foreign types in the public API that ADR 0027 does not allow."),
    "new foreign type in the public API",
)
EXHAUSTIVE = Baseline(
    "exhaustive.baseline",
    baseline_header("Public structs and enums without #[non_exhaustive], which ADR 0027 requires."),
    "new public type without #[non_exhaustive]",
)

ANNOTATIONS = re.compile(r'(?:#\[(?:"[^"]*"|[^\]"])*\]\s+)+')
QUALIFIED_PATH = re.compile(r"(?<![\w:])([A-Za-z_]\w*)(?:::(?:\w+|\*))+")
LOCAL_ROOTS = frozenset({"crate", "self", "super"})
PRIMITIVES = frozenset(
    {
        *("bool", "char", "str"),
        *("f16", "f32", "f64", "f128"),
        *("i8", "i16", "i32", "i64", "i128", "isize"),
        *("u8", "u16", "u32", "u64", "u128", "usize"),
    }
)
ERROR_ALIAS = re.compile(r"pub type \S.*::(?:Err|Error) = alloc::string::String$")
RUST_LITERALS = re.compile(
    r"""//[^\n]*|/\*.*?\*/|\bb?r(?P<hashes>\#*)".*?"(?P=hashes)|"(?:\\.|[^"\\])*"|'(?:\\.[^']*|[^'\\])'""",
    re.DOTALL,
)
RUST_SCOPES = re.compile(r"\bmod\s+(?P<module>\w+)\s*\{|(?P<open>\{)|(?P<close>\})|(?P<attribute>#!?\[[^\]]*\])")
DOC_HIDDEN = re.compile(r"\bdoc\s*\([^)]*\bhidden\b")
PRIVATE_MODULE = "__private"
BEFORE_PRIVATE_MODULE = re.compile(rf"\s*(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?mod\s+{PRIVATE_MODULE}\b")
SEMVER_CRATE = re.compile(r"^\s*Checking (\S+) v(\d+)\.\S+ -> v(\d+)\.")
SEMVER_CHECKS = re.compile(r"^\s*Checked \[[^\]]*\] (\d+) checks")

Snapshots = dict[str, list[str]]


class SemverRun(NamedTuple):
    """What cargo-semver-checks did for one crate."""

    baseline_major: int
    current_major: int
    checks: int


class GateError(Exception):
    """The check could not run."""


def spec_dir(root: Path, crate: str) -> Path:
    """Return the directory with the snapshots and the baseline of a crate."""
    return root / "crates" / crate / "tests" / "public-api"


def after_generics(text: str) -> Iterator[tuple[int, str]]:
    """Yield the characters outside `<...>` with their positions; the `>` of an arrow closes nothing."""
    depth = 0
    for position, char in enumerate(text):
        if char == "<":
            depth += 1
        elif char == ">" and text[position - 1 : position] != "-":
            depth -= 1
        elif depth == 0:
            yield position, char


def item_name(line: str) -> str:
    """Return the kind and path of a snapshot line, without its signature, so that a baseline survives an edit to it."""
    text = ANNOTATIONS.sub("", line, count=1) if line.startswith("#[") else line
    if not text.startswith("pub "):
        return text.split(" where ")[0]
    text = text.removeprefix("pub ")
    kind = "item"
    # An ABI is a bare word (`c`), or a quoted string when cargo-public-api has no name for it. ~keep
    while word := re.match(r'(\w+|"[^"]*") ', text):
        kind, text = word[1], text[word.end() :]
    if kind == "use":
        return f"use {text.split(' = ')[0]}"
    path = ""
    for position, char in after_generics(text):
        if char in "( =" or text[position : position + 2] == ": ":
            break
        path += char
    return f"{kind} {path}" if path else f"{kind} {text}"


def foreign_paths(line: str) -> set[str]:
    """Return the paths in a snapshot line whose crate is neither allowed nor part of Spikard."""
    found = set()
    for match in QUALIFIED_PATH.finditer(ANNOTATIONS.sub("", line, count=1)):
        crate = match[1]
        # An uppercase first segment is a generic parameter, as in `T::Item`. ~keep
        if any(char.isupper() for char in crate) or crate in LOCAL_ROOTS | PRIMITIVES | ALLOWED_CRATES:
            continue
        if crate != "spikard" and not crate.startswith("spikard_"):
            found.add(match[0])
    return found


def untracked_items(snapshots: Snapshots) -> list[str]:
    """Return the lines with a path from a Spikard crate that has no snapshot."""
    tracked = {crate.replace("-", "_") for crate in CRATES}
    lines = sorted({line for snapshot in snapshots.values() for line in snapshot})
    return [
        line
        for line in lines
        if any(match[1].startswith("spikard_") and match[1] not in tracked for match in QUALIFIED_PATH.finditer(line))
    ]


def foreign_entries(snapshots: Snapshots) -> set[str]:
    """Return one baseline entry for each item and foreign path in the snapshots of a crate."""
    lines = {line for snapshot in snapshots.values() for line in snapshot}
    return {f"{item_name(line)} => {path}" for line in lines for path in foreign_paths(line)}


def result_errors(line: str) -> Iterator[str]:
    """Yield the error type of every two-argument `Result` in a line."""
    marker = "core::result::Result<"
    start = line.find(marker)
    while start != -1:
        depth, argument, arguments = 0, "", []
        for position in range(start + len(marker), len(line)):
            char = line[position]
            closes = char in ")]" or (char == ">" and line[position - 1] != "-")
            if closes and depth == 0:
                break
            depth += (char in "<([") - closes
            if char == "," and depth == 0:
                arguments.append(argument)
                argument = ""
            else:
                argument += char
        arguments.append(argument)
        if len(arguments) == 2:  # noqa: PLR2004
            yield arguments[1].strip()
        start = line.find(marker, start + 1)


def string_errors(snapshots: Snapshots) -> list[str]:
    """Return the lines that report an error as a `String`."""
    lines = sorted({line for snapshot in snapshots.values() for line in snapshot})
    return [line for line in lines if ERROR_ALIAS.search(line) or "alloc::string::String" in result_errors(line)]


def blank(match: re.Match[str]) -> str:
    """Replace a comment or literal, but keep its line breaks."""
    return "\n" * match[0].count("\n") or " "


def hidden_lines(source: str) -> list[int]:
    """Return the lines of the #[doc(hidden)] attributes outside a `__private` module."""
    code = RUST_LITERALS.sub(blank, source)
    scopes: list[str | None] = []
    found = []
    for match in RUST_SCOPES.finditer(code):
        if match["module"]:
            scopes.append(match["module"])
        elif match["open"]:
            scopes.append(None)
        elif match["close"]:
            if scopes:
                scopes.pop()
        elif (
            DOC_HIDDEN.search(match["attribute"])
            and PRIVATE_MODULE not in scopes
            and not BEFORE_PRIVATE_MODULE.match(code, match.end())
        ):
            found.append(code.count("\n", 0, match.start()) + 1)
    return found


def doc_hidden(root: Path, crate: str) -> tuple[int, list[str]]:
    """Return the number of source files of a crate, and its hidden items outside `__private`."""
    files = sorted((root / "crates" / crate / "src").rglob("*.rs"))
    found = []
    for file in files:
        path = file.relative_to(root)
        if PRIVATE_MODULE in path.with_suffix("").parts:
            continue
        found += [f"{path.as_posix()}:{line}" for line in hidden_lines(file.read_text(encoding="utf-8"))]
    return len(files), found


def missing_with_all_features(snapshots: Snapshots) -> list[str]:
    """Return the default items that a build with all features does not have."""
    return sorted(set(snapshots["default"]) - set(snapshots["all"]))


def read_lines(path: Path) -> list[str]:
    """Return the lines of a snapshot or baseline without blank lines and comments."""
    if not path.is_file():
        raise GateError(f"{path} does not exist; run `{UPDATE_COMMAND}`")
    return entries_in(path.read_text(encoding="utf-8"))


def entries_in(text: str) -> list[str]:
    """Return the lines that are neither blank nor a comment; an attribute starts with `#[`, a comment with `# `."""
    return [line for line in text.splitlines() if line.strip() and not line.startswith("# ")]


def read_snapshots(root: Path, crate: str) -> Snapshots:
    """Read the committed snapshots of a crate."""
    return {name: read_lines(spec_dir(root, crate) / f"{name}.txt") for name in FEATURE_SETS}


def exhaustive_entries(snapshots: Snapshots) -> set[str]:
    """Return one baseline entry for each struct and enum that a later release could not extend."""
    entries = set()
    for line in {line for snapshot in snapshots.values() for line in snapshot}:
        annotations = ANNOTATIONS.match(line)
        item = line[annotations.end() :] if annotations else line
        if item.startswith(("pub struct ", "pub enum ")) and "#[non_exhaustive]" not in line.removesuffix(item):
            entries.add(item_name(item))
    return entries


def baseline_errors(root: Path, crate: str, baseline: Baseline, found: set[str], base: str | None) -> list[str]:
    """Return why the baseline does not match what was found, or grew since the base commit."""
    path = spec_dir(root, crate) / baseline.name
    known = set(read_lines(path))
    errors = [f"{baseline.violation}: {entry}" for entry in sorted(found - known)]
    errors += [
        f"fixed entry still in {baseline.name}, run `{UPDATE_COMMAND}`: {entry}" for entry in sorted(known - found)
    ]
    if base:
        before = baseline_at(root, base, path)
        if before is not None:
            errors += [f"{baseline.name} grew since {base}: {entry}" for entry in sorted(known - before)]
    return errors


def baseline_at(root: Path, base: str, path: Path) -> set[str] | None:
    """Return the baseline at a commit, or None when the commit does not have one."""
    git = ("git", "-C", str(root))
    capture(*git, "rev-parse", "--verify", f"{base}^{{commit}}")
    name = path.relative_to(root).as_posix()
    if not capture(*git, "ls-tree", "--name-only", "--full-tree", base, "--", name).strip():
        return None
    return set(entries_in(capture(*git, "show", f"{base}:{name}")))


def capture(*command: str, env: dict[str, str] | None = None) -> str:
    """Run a command and return its output; the command's own errors go to stderr."""
    environment = {**os.environ, **(env or {})}
    try:
        result = subprocess.run(command, stdout=subprocess.PIPE, text=True, check=False, env=environment)  # noqa: S603
    except FileNotFoundError as error:
        raise GateError(f"{command[0]} is not installed") from error
    if result.returncode:
        raise GateError(f"`{' '.join(command)}` exited with {result.returncode}")
    return result.stdout


def re_exports(document: dict) -> dict[str, str]:
    """Map each re-export of another crate's item in a rustdoc JSON document to the path of that item."""
    index, paths = document["index"], document["paths"]
    parents = {
        str(child): identifier
        for identifier, item in index.items()
        for child in item["inner"].get("module", {}).get("items", [])
    }

    def module_path(identifier: str) -> str:
        names = []
        while identifier in parents:
            identifier = parents[identifier]
            names.append(index[identifier]["name"])
        return "::".join(reversed(names)) or index[str(document["root"])]["name"]

    found = {}
    for identifier, item in index.items():
        if item["crate_id"] != 0:
            continue
        if external := item["inner"].get("extern_crate"):
            name = external["rename"] or external["name"]
            found[f"pub extern crate {module_path(identifier)}::{name}"] = f"{external['name']}::*"
            continue
        use = item["inner"].get("use")
        # A glob shows its source already, and a primitive has no id. ~keep
        if not use or use["is_glob"] or use["id"] is None:
            continue
        target = str(use["id"])
        if index.get(target, {}).get("crate_id", 1) == 0:
            continue
        source = "::".join(paths[target]["path"]) if target in paths else use["source"]
        found[f"pub use {module_path(identifier)}::{use['name']}"] = source
    return found


def with_sources(lines: list[str], exports: dict[str, str]) -> list[str]:
    """Add the source to each re-export; list one that the snapshot shows under another path at the end."""
    shown = set(lines)
    named = [f"{line} = {exports[line]}" if line in exports else line for line in lines]
    return named + sorted(f"{line} = {source}" for line, source in exports.items() if line not in shown)


def has_features(root: Path, crate: str) -> bool:
    """Tell whether a build of the crate with all features can differ from the default build."""
    manifest = tomllib.loads((root / "crates" / crate / "Cargo.toml").read_text(encoding="utf-8"))
    optional = any(
        isinstance(dependency, dict) and dependency.get("optional")
        for table in (manifest, *manifest.get("target", {}).values())
        for dependency in table.get("dependencies", {}).values()
    )
    return optional or bool(set(manifest.get("features", {})) - {"default"})


def build_snapshot(root: Path, crate: str, features: str) -> list[str]:
    """Build the rustdoc JSON of a crate with one feature set, and return its public API."""
    library = crate.replace("-", "_")
    manifest = str(root / "Cargo.toml")
    # Both feature sets write <crate>.json, and Cargo does not write it again for an unchanged build. ~keep
    target = root / "target" / "public-api" / features
    command = ["cargo", "rustdoc", "--locked", "--manifest-path", manifest, "--package", crate, "--lib"]
    command += ["--target-dir", str(target), *(["--all-features"] if features == "all" else [])]
    # next-solver: cargo-public-api passes it as the workaround for rust-lang/rust#162274. ~keep
    command += ["--", "-Zunstable-options", "--output-format=json", "-Znext-solver=coherence"]
    # rustdoc JSON is unstable. This allows it for one crate on the pinned toolchain, without a nightly. ~keep
    capture(*command, env={"RUSTC_BOOTSTRAP": library})
    output = target / "doc" / f"{library}.json"
    if not output.is_file():
        raise GateError(f"rustdoc did not write {output}")
    omit = "--omit=blanket-impls,auto-trait-impls"
    listing = capture(
        "cargo", "public-api", "--manifest-path", manifest, "--color=never", omit, "--rustdoc-json", str(output)
    )
    return with_sources(entries_in(listing), re_exports(json.loads(output.read_text(encoding="utf-8"))))


def build_snapshots(root: Path, crate: str) -> Snapshots:
    """Build the public API of a crate for every feature set."""
    default = build_snapshot(root, crate, "default")
    everything = build_snapshot(root, crate, "all") if has_features(root, crate) else default
    return {"default": default, "all": everything}


def require_public_api() -> None:
    """Fail unless the pinned cargo-public-api is installed; another version can print the same API differently."""
    required = f"cargo-public-api {PUBLIC_API_VERSION} is required; run `{PUBLIC_API_INSTALL}`"
    try:
        version = capture("cargo", "public-api", "--version").split()
    except GateError as error:
        raise GateError(required) from error
    if version[-1:] != [PUBLIC_API_VERSION]:
        raise GateError(required)


def snapshot_errors(root: Path, crate: str, built: Snapshots, committed: Snapshots) -> list[str]:
    """Return one error with a diff for each committed snapshot that differs from the build."""
    errors = []
    for name in FEATURE_SETS:
        path = (spec_dir(root, crate) / f"{name}.txt").relative_to(root).as_posix()
        diff = list(difflib.unified_diff(committed[name], built[name], path, "current code", lineterm="", n=0))
        if diff:
            errors.append("\n".join((f"{path} is out of date, run `{UPDATE_COMMAND}`", *diff)))
    return errors


def check_crate(root: Path, crate: str, *, build: bool, base: str | None) -> tuple[dict[str, list[str]], list[str]]:
    """Return the findings of each rule for a crate, and the errors that no rule covers."""
    committed = read_snapshots(root, crate)
    current = build_snapshots(root, crate) if build else committed
    errors = snapshot_errors(root, crate, current, committed)
    errors += [f"the {name} snapshot has no items" for name in FEATURE_SETS if not current[name]]
    files, hidden = doc_hidden(root, crate)
    if not files:
        errors.append("no source file found")
    findings = {
        "foreign-path": baseline_errors(root, crate, FOREIGN_PATHS, foreign_entries(current), base),
        "string-error": string_errors(current),
        "doc-hidden": hidden,
        "feature-superset": missing_with_all_features(current),
        "untracked-crate": untracked_items(current),
        "exhaustive": baseline_errors(root, crate, EXHAUSTIVE, exhaustive_entries(current), base),
    }
    counts = ", ".join(f"{len(current[name])} items with {name} features" for name in FEATURE_SETS)
    foreign, exhaustive = (len(read_lines(spec_dir(root, crate) / b.name)) for b in (FOREIGN_PATHS, EXHAUSTIVE))
    print(
        f"{crate}: examined {counts} and {files} source files; "
        f"{foreign} known foreign types, {exhaustive} known exhaustive types"
    )
    return findings, errors


def check(root: Path, *, build: bool, base: str | None) -> int:
    """Apply the rules to every crate."""
    if build:
        require_public_api()
    failures = 0
    for crate in CRATES:
        findings, errors = check_crate(root, crate, build=build, base=base)
        for rule in RULES:
            mode = "enforced" if rule in ENFORCED else "report only"
            print(f"  {rule} ({mode}): {len(findings[rule])} found")
            if rule in ENFORCED:
                errors += [f"{rule}: {finding}" for finding in findings[rule]]
            else:
                print_all("    ", findings[rule])
        for error in errors:
            print(f"::error::{crate}: {error}", file=sys.stderr)
        failures += len(errors)
    print(f"checked {len(CRATES)} crates, {failures} errors")
    return 1 if failures else 0


def print_all(prefix: str, lines: Iterable[str]) -> None:
    """Print each line with a prefix."""
    for line in lines:
        print(f"{prefix}{line}")


def write_snapshots(root: Path, crate: str, built: Snapshots) -> list[str]:
    """Write the snapshots and shrink the baselines; return the violations that are not in a baseline."""
    directory = spec_dir(root, crate)
    directory.mkdir(parents=True, exist_ok=True)
    for name in FEATURE_SETS:
        (directory / f"{name}.txt").write_text("\n".join(built[name]) + "\n", encoding="utf-8")
    added = []
    for baseline, found in ((FOREIGN_PATHS, foreign_entries(built)), (EXHAUSTIVE, exhaustive_entries(built))):
        path = directory / baseline.name
        # The first snapshot accepts what exists. `check --base` stops a deleted baseline from growing this way. ~keep
        known = set(read_lines(path)) if path.is_file() else found
        path.write_text(baseline.header + "".join(f"{entry}\n" for entry in sorted(found & known)), encoding="utf-8")
        added += [f"{baseline.violation}: {entry}" for entry in sorted(found - known)]
    return added


def snapshot(root: Path) -> int:
    """Build and write the snapshots of every crate; fail when a crate has a new violation."""
    require_public_api()
    added = 0
    for crate in CRATES:
        built = build_snapshots(root, crate)
        if not all(built.values()):
            raise GateError(f"{crate} has no public items")
        new = write_snapshots(root, crate, built)
        added += len(new)
        print(f"{crate}: wrote {len(built['default'])} default items and {len(built['all'])} items with all features")
        for error in new:
            print(f"::error::{crate}: {error}", file=sys.stderr)
    print(f"wrote {len(CRATES)} crates, {added} new violations")
    return 1 if added else 0


def semver_runs(lines: Iterable[str]) -> dict[str, SemverRun]:
    """Return the compared major versions and the number of checks for each crate in cargo-semver-checks output."""
    runs: dict[str, SemverRun] = {}
    crate = ""
    for line in lines:
        if match := SEMVER_CRATE.match(line):
            crate = match[1]
            runs[crate] = SemverRun(int(match[2]), int(match[3]), 0)
        elif (match := SEMVER_CHECKS.match(line)) and crate:
            runs[crate] = runs[crate]._replace(checks=int(match[1]))
    return runs


def semver_verdict(status: int, runs: dict[str, SemverRun], *, allow_breaking: bool) -> list[str]:
    """Return why the semver check fails; empty when it passes."""
    if status not in {0, SEMVER_VIOLATION}:
        return [f"cargo semver-checks could not complete: exit status {status}"]
    if idle := [crate for crate in CRATES if crate not in runs or not runs[crate].checks]:
        return [f"cargo semver-checks ran no check on {', '.join(idle)}"]
    if status == 0:
        return []
    # The exit status does not say which crate broke, so every crate must allow it. ~keep
    same_major = [run for run in runs.values() if run.current_major <= run.baseline_major]
    if not same_major:
        print("The public API has breaking changes, and the version is a new major version.")
        return []
    if any(run.current_major for run in same_major):
        return ["the public API has breaking changes; they need a new major version"]
    if allow_breaking:
        print("The public API has breaking changes, and the breaking-change label is set.")
        return []
    return [
        "the public API has breaking changes; add the breaking-change label to the pull request, then rerun this job"
    ]


def semver(root: Path, *, allow_breaking: bool) -> int:
    """Compare every crate with its last published release."""
    command = ["cargo", "semver-checks", "check-release", "--manifest-path", str(root / "Cargo.toml"), "--color=never"]
    # Without a release type, a version bump that allows breaking changes skips every check. semver_verdict accepts
    # the breaking changes of a new major version. ~keep
    command += ["--release-type=minor", *(f"--package={crate}" for crate in CRATES)]
    lines = []
    try:
        with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) as process:  # noqa: S603
            for line in process.stdout or ():
                print(line, end="", flush=True)
                lines.append(line)
    except FileNotFoundError as error:
        raise GateError("cargo is not installed") from error
    runs = semver_runs(lines)
    errors = semver_verdict(process.returncode, runs, allow_breaking=allow_breaking)
    checks = sum(run.checks for run in runs.values())
    print(f"checked {len(runs)} crates with {checks} semver checks, {len(errors)} errors")
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if errors else 0


def parse_arguments(argv: list[str]) -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(description=(__doc__ or "").partition("\n")[0])
    parser.add_argument("--root", type=Path, default=ROOT, help="repository to check (default: this one)")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("snapshot", help="write the snapshots and shrink the baselines")
    checker = commands.add_parser("check", help="compare the API with the snapshots and apply the rules")
    checker.add_argument("--no-build", action="store_true", help="apply the rules to the committed snapshots only")
    checker.add_argument("--base", metavar="REF", help="fail when a baseline has an entry it does not have at REF")
    versions = commands.add_parser("semver", help="compare the API with the last published release")
    versions.add_argument("--allow-breaking", action="store_true", help="accept breaking changes before 1.0")
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    """Run one command."""
    arguments = parse_arguments(argv)
    root = arguments.root.resolve()
    try:
        if arguments.command == "snapshot":
            return snapshot(root)
        if arguments.command == "semver":
            return semver(root, allow_breaking=arguments.allow_breaking)
        return check(root, build=not arguments.no_build, base=arguments.base)
    except GateError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
