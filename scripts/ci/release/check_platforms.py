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
CSHARP = "packages/csharp/Spikard"
VERIFY_JOB = "verify"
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


def matrix_rows(job: dict) -> list[dict]:
    """The matrix entries that carry a target: the `include` list, or an axis of mappings."""
    matrix = matrix_of(job)
    axes = [matrix.get("include", []), *(axis for key, axis in matrix.items() if key != "include")]
    return [row for axis in axes if isinstance(axis, list) for row in axis if isinstance(row, dict) and "target" in row]


def step_input(job: dict, action: str, name: str) -> str:
    """One input of the step that uses an action, or an empty string."""
    for step in job.get("steps", []):
        if f"/{action}@" in step.get("uses", ""):
            return str(step.get("with", {}).get(name, ""))
    return ""


def check_build_job(report: Report, jobs: dict, binding: platforms.Binding) -> None:
    """Compare one build matrix: its targets, their ecosystem names and the runtime axis."""
    where = f"{PUBLISH}: job {binding.build_job}"
    if binding.build_job not in jobs:
        report.require(where, False, "does not exist")
        return
    job = jobs[binding.build_job]
    rows = matrix_rows(job)
    by_triple = {target.triple: target for target in binding.targets}
    report.same(where, (row["target"] for row in rows), by_triple)
    for key, ecosystem in binding.settings.get("matrix_names", {}).items():
        for row in rows:
            target = by_triple.get(row["target"])
            if target:
                expected = target.names.get(ecosystem)
                report.require(
                    where, row.get(key) == expected, f"{key} for {target.triple} is {row.get(key)}, not {expected}"
                )
    if "artifact_runtimes" in binding.settings:
        check_runtime_axis(report, where, job, binding)


def check_runtime_axis(report: Report, where: str, job: dict, binding: platforms.Binding) -> None:
    """Every target needs one leg for each artifact runtime."""
    key, runtimes = binding.settings["runtime_key"], binding.settings["artifact_runtimes"]
    axis = matrix_of(job).get(key)
    if axis:
        report.same(f"{where}: {key}", map(str, axis), runtimes)
        return
    for target in binding.targets:
        found = [str(row.get(key)) for row in matrix_rows(job) if row["target"] == target.triple]
        report.same(f"{where}: {key} for {target.triple}", found, runtimes)


def check_test_job(report: Report, jobs: dict, binding: platforms.Binding) -> None:
    """A Tier 1 binding loads its artifact on every required target before anything is published."""
    if binding.tier != platforms.TIER_1:
        return
    name = binding.settings.get("test_job", "")
    where = f"{PUBLISH}: test job of {binding.key}"
    report.require(where, name in jobs, f"{name or 'test_job'} does not exist")
    if name in jobs:
        required = [target.triple for target in binding.targets if target.required]
        report.same(where, (row["target"] for row in matrix_rows(jobs[name])), required)


def check_publish_workflow(report: Report, root: Path, matrix: platforms.Matrix) -> None:
    """Compare every build matrix and target list in publish.yaml."""
    jobs = read_workflow(root, PUBLISH)["jobs"]
    for binding in matrix.bindings.values():
        check_build_job(report, jobs, binding)
        check_test_job(report, jobs, binding)
    elixir = (target.triple for target in matrix.bindings["elixir"].targets)
    checksums = step_input(jobs["publish-hex"], "generate-elixir-checksums", "targets")
    report.same(f"{PUBLISH}: checksum targets of publish-hex", filter(None, checksums.split(",")), elixir)
    crates = step_input(jobs["publish-crates"], "publish-crates", "crates").split()
    report.same(f"{PUBLISH}: crates of publish-crates", crates, matrix.registries["crates"].packages)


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
    check_verify_workflow,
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
