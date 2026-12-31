"""Check the build matrices, the package metadata and the support page against platforms.toml.

usage: check_platforms.py [--write-docs] [repository-root]

Prints how many facts were compared, and exits 1 when one disagrees or when nothing was compared.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from pathlib import Path
from typing import TYPE_CHECKING

import platforms
import yaml

if TYPE_CHECKING:
    from collections.abc import Callable, Iterable

PUBLISH = ".github/workflows/publish.yaml"
VERIFY = ".github/workflows/test-published-packages.yaml"
MISE = "mise.toml"
CSHARP = "packages/csharp/Spikard"
VERIFY_JOB = "verify"
GLIBC = "linux-gnu"
# The glibc of what a Linux library is linked on. A runner or image that is not listed has no known version. ~keep
BUILD_GLIBC = {"ubuntu-24.04": "2.39", "ubuntu-24.04-arm": "2.39", "bookworm": "2.36", "manylinux2014": "2.17"}
NAPI_CROSS_GLIBC = "2.17"
REPORT_JOB = "report"


class Report:
    """Collects comparisons, so that a check that compared nothing is visible."""

    def __init__(self) -> None:
        """Start with nothing compared."""
        self.compared = 0
        self.errors: list[str] = []

    def same(self, where: str, found: Iterable[str], expected: Iterable[str]) -> None:
        """Compare two sets of names; an empty expected set is itself an error."""
        found, expected = set(found), set(expected)
        self.compared += 1
        if not expected:
            self.errors.append(f"{where}: platforms.toml expects nothing here")
        if missing := sorted(expected - found):
            self.errors.append(f"{where}: missing {', '.join(missing)}")
        if surplus := sorted(found - expected):
            self.errors.append(f"{where}: not in platforms.toml: {', '.join(surplus)}")

    def require(self, where: str, holds: bool, problem: str) -> None:
        """Record one yes-or-no comparison."""
        self.compared += 1
        if not holds:
            self.errors.append(f"{where}: {problem}")


def read_workflow(root: Path, path: str) -> dict:
    """Parse one workflow."""
    return yaml.safe_load((root / path).read_text(encoding="utf-8"))


def matrix_of(job: dict) -> dict:
    """The job's matrix, empty when it has none."""
    return job.get("strategy", {}).get("matrix", {})


def check_no_exclusions(report: Report, where: str, job: dict) -> None:
    """The coverage checks read the declared legs, so a matrix must not take any of them away."""
    report.require(where, "exclude" not in matrix_of(job), "excludes matrix legs, which this check does not read")


def matrix_rows(job: dict) -> list[dict]:
    """The matrix entries that carry a target: the `include` list, or an axis of mappings."""
    matrix = matrix_of(job)
    axes = [matrix.get("include", []), *(axis for key, axis in matrix.items() if key != "include")]
    return [row for axis in axes if isinstance(axis, list) for row in axis if isinstance(row, dict) and "target" in row]


def step_input(job: dict, action: str, name: str) -> str:
    """One input of the first step that uses an action, or of any step when none is named; else an empty string."""
    for step in job.get("steps", []):
        inputs = step.get("with", {})
        if f"/{action}@" in step.get("uses", "") or (not action and name in inputs):
            return str(inputs.get(name, ""))
    return ""


def check_matrix_names(report: Report, where: str, rows: list[dict], binding: platforms.Binding) -> None:
    """Every matrix row carries the ecosystem name of its target."""
    by_triple = {target.triple: target for target in binding.targets}
    for key, ecosystem in binding.settings.get("matrix_names", {}).items():
        for row in rows:
            if target := by_triple.get(row["target"]):
                expected = target.names.get(ecosystem)
                report.require(
                    where, row.get(key) == expected, f"{key} for {target.triple} is {row.get(key)}, not {expected}"
                )


def check_no_included_targets(report: Report, where: str, job: dict, key: str) -> None:
    """A matrix with a runtime axis must take its targets from an axis too."""
    # ~keep An `include` row with a target does not cross with the runtime axis: a later row overwrites the target of
    # ~keep an earlier one, so that only some pairs run. The target is in the row or in a mapping of the row.
    included = any(
        "target" in value
        for row in matrix_of(job).get("include", [])
        for value in (row, *row.values())
        if isinstance(value, dict)
    )
    report.require(where, not included, f"takes targets from `include` next to the {key} axis, not from an axis")


def check_build_job(report: Report, jobs: dict, binding: platforms.Binding) -> None:
    """Compare one build matrix: its targets, their ecosystem names and the runtime axis."""
    where = f"{PUBLISH}: job {binding.build_job}"
    if binding.build_job not in jobs:
        report.require(where, False, "does not exist")
        return
    job = jobs[binding.build_job]
    rows = matrix_rows(job)
    report.same(where, (row["target"] for row in rows), (target.triple for target in binding.targets))
    check_matrix_names(report, where, rows, binding)
    if "artifact_runtimes" in binding.settings:
        check_runtime_axis(report, where, job, binding)


def check_runtime_axis(report: Report, where: str, job: dict, binding: platforms.Binding) -> None:
    """Every target needs one leg for each artifact runtime."""
    key, runtimes = binding.settings["runtime_key"], binding.settings["artifact_runtimes"]
    check_no_exclusions(report, where, job)
    axis = matrix_of(job).get(key)
    if axis:
        report.same(f"{where}: {key}", map(str, axis), runtimes)
        check_no_included_targets(report, where, job, key)
        return
    for target in binding.targets:
        found = [str(row.get(key)) for row in matrix_rows(job) if row["target"] == target.triple]
        report.same(f"{where}: {key} for {target.triple}", found, runtimes)


def check_package_job(report: Report, jobs: dict, binding: platforms.Binding) -> None:
    """A package that holds every artifact runtime is assembled for every target, and tested on each runtime."""
    if "package_job" not in binding.settings:
        return
    name, runtimes = binding.settings["package_job"], binding.settings["artifact_runtimes"]
    where = f"{PUBLISH}: job {name}"
    job = jobs.get(name, {})
    rows = matrix_rows(job)
    report.same(where, (row["target"] for row in rows), (target.triple for target in binding.targets))
    check_matrix_names(report, where, rows, binding)
    versions = str(job.get("env", {}).get("RUBY_VERSIONS", "")).split()
    report.same(f"{where}: RUBY_VERSIONS", versions, runtimes)
    test_job, key = jobs.get(binding.settings["test_job"], {}), binding.settings["runtime_key"]
    check_no_exclusions(report, f"{PUBLISH}: job {binding.settings['test_job']}", test_job)
    if key in matrix_of(test_job):
        check_no_included_targets(report, f"{PUBLISH}: job {binding.settings['test_job']}", test_job, key)
    tested = matrix_of(test_job).get(key, [])
    report.same(f"{PUBLISH}: versions of {binding.settings['test_job']}", map(str, tested), runtimes)
    report.same(f"platforms.toml: artifact_runtimes of {binding.key}", runtimes, binding.settings["runtimes"])


def linked_glibc(job: dict, row: dict) -> str:
    """The glibc version a matrix row links against: a pinned floor, else that of its container or runner."""
    if row.get("use_napi_cross"):
        return NAPI_CROSS_GLIBC
    if pinned := re.search(r"\d+\.\d+", step_input(job, "", "glibc-version")):
        return pinned[0]
    architecture = row["target"].partition("-")[0]
    wheel_image = step_input(job, "build-python-wheels", f"manylinux-{architecture}-image")
    place = wheel_image or str(row.get("image", "")).rpartition("-")[2] or row["os"]
    return BUILD_GLIBC.get(place, f"unknown ({place})")


def check_glibc(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """The glibc version on the support page is the one every Linux glibc leg links against."""
    jobs = read_workflow(root, PUBLISH)["jobs"]
    for binding in matrix.bindings.values():
        job = jobs.get(binding.build_job, {})
        found = {linked_glibc(job, row) for row in matrix_rows(job) if row["target"].endswith(GLIBC)}
        report.same(f"{PUBLISH}: glibc of {binding.build_job}", found, [binding.settings["glibc"]])


def tested_runtimes(root: Path, job: dict, binding: platforms.Binding) -> set[str]:
    """The language versions that the published-package test of a binding runs on."""
    test = binding.settings["published_test"]
    if axis := test.get("axis"):
        matrix = matrix_of(job)
        return {str(value) for value in matrix.get(axis, [])} | {
            str(row[axis]) for row in matrix.get("include", []) if axis in row
        }
    tool = test["tool"]
    if step_input(job, "setup-mise", "tools") != tool:
        return set()
    version = tomllib.loads((root / MISE).read_text(encoding="utf-8"))["tools"][tool]
    listed = (
        runtime for runtime in binding.settings["runtimes"] if re.search(rf"(^|-){re.escape(runtime)}\.", version)
    )
    return set(listed) or {version}


def check_runtimes(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """Every language version on the support page has a published-package test, and no other one is tested."""
    jobs = read_workflow(root, VERIFY)["jobs"]
    for binding in matrix.bindings.values():
        if binding.settings["runtimes"]:
            job = jobs.get(binding.settings["published_test"]["job"], {})
            where = f"{VERIFY}: versions tested for {binding.key}"
            report.same(where, tested_runtimes(root, job, binding), binding.settings["runtimes"])


def check_test_job(report: Report, jobs: dict, binding: platforms.Binding) -> None:
    """A Tier 1 binding loads its artifact on every required target before anything is published.

    Another binding may name a test job, which then covers every target of the binding.
    """
    tier_1 = binding.tier == platforms.TIER_1
    if not tier_1 and "test_job" not in binding.settings:
        return
    name = binding.settings.get("test_job", "")
    where = f"{PUBLISH}: test job of {binding.key}"
    report.require(where, name in jobs, f"{name or 'test_job'} does not exist")
    if name in jobs:
        expected = [target.triple for target in binding.targets if target.required or not tier_1]
        report.same(where, (row["target"] for row in matrix_rows(jobs[name])), expected)


def check_publish_workflow(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """Compare every build matrix and target list in publish.yaml."""
    jobs = read_workflow(root, PUBLISH)["jobs"]
    for binding in matrix.bindings.values():
        check_build_job(report, jobs, binding)
        check_test_job(report, jobs, binding)
        check_package_job(report, jobs, binding)
    expected = matrix.registries["crates"].packages
    # The action takes one version, and a preview crate has another one than the rest, so there can be several steps. ~keep
    crates = [
        crate
        for step in jobs["publish-crates"]["steps"]
        if "/publish-crates@" in step.get("uses", "")
        for crate in step["with"]["crates"].split()
    ]
    report.same(f"{PUBLISH}: crates of publish-crates", crates, expected)
    packaged = [
        crate for step in jobs["package-crates"]["steps"] for crate in re.findall(r"-p (\S+)", step.get("run", ""))
    ]
    report.same(f"{PUBLISH}: crates of package-crates", packaged, expected)


def check_no_nightly(report: Report, root: Path) -> None:
    """No release build uses a nightly toolchain."""
    for file in sorted((root / ".github/workflows").glob("publish*.yaml")):
        lines = file.read_text(encoding="utf-8").splitlines()
        nightly = [
            str(number)
            for number, line in enumerate(lines, 1)
            if re.search(r"\bnightly\b|RUSTC_BOOTSTRAP", line) and not line.lstrip().startswith("#")
        ]
        where = file.relative_to(root).as_posix()
        report.require(where, not nightly, f"a nightly toolchain is used on line {', '.join(nightly)}")


def check_verify_workflow(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """Each registry has a verification output, and each test job waits for its own registry only."""
    jobs = read_workflow(root, VERIFY)["jobs"]
    report.same(f"{VERIFY}: outputs of {VERIFY_JOB}", jobs[VERIFY_JOB]["outputs"], matrix.registries)
    tests = {registry.test_job: key for key, registry in matrix.registries.items() if registry.test_job}
    report.same(f"{VERIFY}: test jobs", (name for name in jobs if name.startswith("test-")), tests)
    for name, registry in tests.items():
        gates = re.findall(r"needs\.verify\.outputs(?:\.([\w-]+)|\['([^']+)'\])", str(jobs.get(name, {}).get("if", "")))
        report.same(f"{VERIFY}: gate of {name}", (dotted or indexed for dotted, indexed in gates), [registry])
    report.same(f"{VERIFY}: needs of {REPORT_JOB}", jobs[REPORT_JOB]["needs"], jobs.keys() - {REPORT_JOB})


def check_node_metadata(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """The npm package lists exactly the platform packages that are built."""
    path = "crates/spikard-node/package.json"
    manifest = json.loads((root / path).read_text(encoding="utf-8"))
    targets = matrix.bindings["node"].targets
    packages = (f"{manifest['name']}-{target.names['node']}" for target in targets)
    report.same(f"{path}: optionalDependencies", manifest["optionalDependencies"], packages)
    report.same(f"{path}: napi.targets", manifest["napi"]["targets"], (target.triple for target in targets))


def check_nuget_metadata(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """runtime.json and the project file list exactly the RIDs that have a runtime package."""
    rids = [target.names["nuget"] for target in matrix.bindings["csharp"].targets]
    path = f"{CSHARP}/runtime.json.template"
    runtimes = json.loads((root / path).read_text(encoding="utf-8"))["runtimes"]
    report.same(path, runtimes, rids)
    for rid, entry in runtimes.items():
        packages = [package for group in entry.values() if isinstance(group, dict) for package in group]
        report.require(path, packages == [f"Spikard.runtime.{rid}"], f"{rid} does not map to its own runtime package")
    path = f"{CSHARP}/Spikard.csproj"
    found = re.search(r"<RuntimeIdentifiers>([^<]*)<", (root / path).read_text(encoding="utf-8"))
    report.same(f"{path}: RuntimeIdentifiers", found[1].split(";") if found else [], rids)


def check_elixir_metadata(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """alef.toml renders the targets that the Hex package downloads."""
    crates = tomllib.loads((root / "alef.toml").read_text(encoding="utf-8"))["crates"]
    found = next((crate["elixir"]["nif_targets"] for crate in crates if "elixir" in crate), [])
    report.same("alef.toml: nif_targets", found, (target.triple for target in matrix.bindings["elixir"].targets))


def check_docs(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """The support page is the rendered file."""
    page = root / platforms.DOCS_PAGE
    current = page.read_text(encoding="utf-8") if page.is_file() else ""
    report.require(platforms.DOCS_PAGE, current == platforms.docs_page(matrix), "is stale; run with --write-docs")


CHECKS: tuple[Callable[[Report, Path, platforms.Matrix], None], ...] = (
    check_publish_workflow,
    check_glibc,
    check_verify_workflow,
    check_runtimes,
    check_node_metadata,
    check_nuget_metadata,
    check_elixir_metadata,
    check_docs,
)


def main(argv: list[str]) -> int:
    """Run every check and print what was compared."""
    parser = argparse.ArgumentParser(description="Check the repository against platforms.toml.")
    parser.add_argument("root", nargs="?", type=Path, default=platforms.ROOT)
    parser.add_argument("--write-docs", action="store_true", help="render the support page before checking")
    arguments = parser.parse_args(argv)
    matrix = platforms.load(arguments.root)
    if arguments.write_docs:
        (arguments.root / platforms.DOCS_PAGE).write_text(platforms.docs_page(matrix), encoding="utf-8")
    report = Report()
    check_no_nightly(report, arguments.root)
    for check in CHECKS:
        check(report, arguments.root, matrix)
    print(
        f"compared {report.compared} facts for {len(matrix.targets)} targets, {len(matrix.bindings)} bindings and "
        f"{len(matrix.registries)} registries, found {len(report.errors)} errors"
    )
    if not report.compared:
        report.errors.append("nothing was compared")
    for error in report.errors:
        print(f"::error::{error}", file=sys.stderr)
    return 1 if report.errors else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
