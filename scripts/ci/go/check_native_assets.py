#!/usr/bin/env python3
"""Compare every place that names the Go native library archives with platforms.toml.

platforms.toml is the one list: `[bindings.go]` has the archive name, and its targets follow from the tier. alef-ext
reads its copy, `[go_native]` in spikard-http.toml, and generates the installer and the link flags from that. The
release builds each archive with a checksum file, and tests the installer on every target before and after publishing.
"""

from __future__ import annotations

import re
import sys
import tomllib
from fnmatch import fnmatch
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "release"))

import platforms  # noqa: E402

MATRIX = "platforms.toml"
TIERS = platforms.TIER_TABLE
CONFIG = "spikard-http.toml"
INSTALLER = "packages/go/cmd/setup/native_assets.go"
BINDING = "packages/go/binding.go"
SETUP = "packages/go/cmd/setup/main.go"
WORKFLOW = ".github/workflows/publish.yaml"
RELEASED_WORKFLOW = ".github/workflows/test-published-packages.yaml"
RELEASED_JOB = "link-go"
NATIVE_SETUP = "scripts/ci/go/native_setup.py"
IMPORT_LIBRARY = "scripts/ci/go/import_library.py"
WINDOWS_ONLY = "contains(matrix.target, '-windows-')"
CHECKSUM_SUFFIX = ".sha256"
EXAMPLE_VERSION = "1.2.3"


def compare(label: str, found: object, expected: object) -> list[str]:
    """Print one comparison and return a message when it differs."""
    print(f"{label}: {found}")
    return [] if found == expected else [f"{label}: found {found}, expected {expected}"]


def check_config(source: str, asset_name: str, triples: list[str]) -> list[str]:
    """Check the copy that the generator reads."""
    config = tomllib.loads(source).get("go_native", {})
    return [
        *compare(f"{CONFIG} [go_native] name", config.get("asset_name"), asset_name),
        *compare(f"{CONFIG} [go_native] targets", sorted(config.get("targets", [])), triples),
    ]


def check_installer(source: str, asset_name: str, labels: list[str]) -> list[str]:
    """Check the archive name and platforms compiled into cmd/setup."""
    name = re.search(r'^const assetNameTemplate = "(.*)"$', source, re.MULTILINE)
    listed = re.search(r"^var publishedPlatforms = \[\]string\{\n(.*?)^\}", source, re.MULTILINE | re.DOTALL)
    return [
        *compare(f"{INSTALLER} name", name[1] if name else None, asset_name),
        *compare(
            f"{INSTALLER} platforms",
            sorted(re.findall(r'"(.*?)"', listed[1])) if listed else [],
            labels,
        ),
    ]


def check_binding(source: str, labels: list[str]) -> list[str]:
    """Check that the cgo link flags cover the published platforms and no others."""
    linked = re.findall(r"^#cgo \S+ LDFLAGS: -L\$\{SRCDIR\}/\.lib/(\S+)", source, re.MULTILINE)
    # cgo constraints cannot tell musl from glibc, so both use one link-flag line. ~keep
    expected = sorted({label.removesuffix("-musl") for label in labels})
    return compare(f"{BINDING} link flags", sorted(linked), expected)


def check_setup(source: str) -> list[str]:
    """Check that cmd/setup writes a Windows path with slashes, because Go refuses a backslash in a #cgo line."""
    return compare(f"{SETUP} writes slashes", "cacheDir = filepath.ToSlash(cacheDir)" in source, True)


def matrix_rows(job: dict) -> list[tuple[str, str]]:
    """The platform and the target of every leg of a job."""
    rows = job.get("strategy", {}).get("matrix", {}).get("include", [])
    return sorted((row.get("platform", ""), row.get("target", "")) for row in rows)


def input_of(steps: list[dict], action: str, name: str) -> str:
    """One input of the first step that uses an action, or an empty string."""
    found = (step for step in steps if f"/{action}@" in step.get("uses", ""))
    return str(next(found, {}).get("with", {}).get(name, ""))


def runs(step: dict, command: str) -> bool:
    """Whether a step runs a script with these arguments. The YAML parser already dropped the comments."""
    lines = (line.strip() for line in step.get("run", "").splitlines())
    return any(f"{command} " in line and not line.startswith("#") for line in lines)


def order(steps: list[dict]) -> list[str]:
    """What the steps do to an archive, in order. The import library is for Windows only."""
    done = []
    for step in steps:
        if runs(step, IMPORT_LIBRARY) and step.get("if") == WINDOWS_ONLY:
            done.append("import library")
        if runs(step, f"{NATIVE_SETUP} checksum"):
            done.append("checksum")
    return done


def check_build(jobs: dict, binding: platforms.Binding, asset_name: str, rows: list[tuple[str, str]]) -> list[str]:
    """Check that the build job writes each archive with its checksum file and uploads both."""
    label = f"{WORKFLOW} {binding.build_job}"
    job = jobs.get(binding.build_job, {})
    steps = job.get("steps", [])
    template = re.sub(r"\$\{\{[^}]*\bversion\s*\}\}", "{version}", input_of(steps, "build-go-ffi", "archive-name"))
    template = re.sub(r"\$\{\{\s*matrix\.platform\s*\}\}", "{platform}", template)
    uploads = [number for number, step in enumerate(steps) if "/upload-artifact@" in step.get("uses", "")]
    before = steps[: uploads[0]] if uploads else []
    errors = [
        *compare(f"{label} matrix", matrix_rows(job), rows),
        *compare(f"{label} archive name", template, asset_name),
        *compare(f"{label} steps before the upload", order(before), ["import library", "checksum"]),
    ]
    directory = input_of(steps, "build-go-ffi", "output-dir")
    lines = (line.strip() for line in input_of(steps, "upload-artifact", "path").splitlines())
    # The YAML block keeps its comments, and upload-artifact skips them. ~keep
    patterns = [line for line in lines if line and not line.startswith("#")]
    for file in platforms.expand_assets(binding, EXAMPLE_VERSION):
        uploaded = any(fnmatch(f"{directory}/{file}", pattern) for pattern in patterns)
        errors += compare(f"{label} uploads {file}", uploaded, True)
    return errors


def check_assets(binding: platforms.Binding, asset_name: str, labels: list[str]) -> list[str]:
    """Check that platforms.toml expects both files, because the gate and the registry check read it."""
    archives = [asset_name.format(version=EXAMPLE_VERSION, platform=label) for label in labels]
    expected = sorted([*archives, *(f"{archive}{CHECKSUM_SUFFIX}" for archive in archives)])
    return compare(f"{MATRIX} assets", sorted(platforms.expand_assets(binding, EXAMPLE_VERSION)), expected)


def check_tested(path: str, jobs: dict, name: str, command: str, rows: list[tuple[str, str]]) -> list[str]:
    """Check that a job runs the installer on every target."""
    job = jobs.get(name, {})
    tested = any(runs(step, f"{NATIVE_SETUP} {command}") for step in job.get("steps", []))
    return [
        *compare(f"{path} {name} matrix", matrix_rows(job), rows),
        *compare(f"{path} {name} runs cmd/setup", tested, True),
    ]


def check(root: Path) -> list[str]:
    """Return one message per disagreement with platforms.toml."""
    binding = platforms.load(root).bindings["go"]
    archive = next(iter(binding.settings.get("assets", [])), "")
    asset_name = archive.replace("{native}", "{platform}")
    rows = sorted((target.names["native"], target.triple) for target in binding.targets)
    labels, triples = [label for label, _ in rows], sorted(triple for _, triple in rows)
    if not rows or "{platform}" not in asset_name:
        return [f"{MATRIX}: [bindings.go] must have a target and an archive name with {{native}}"]
    print(f"{MATRIX}: {asset_name} for {labels}")

    def check_publish(source: str) -> list[str]:
        jobs = yaml.safe_load(source)["jobs"]
        return [
            *check_build(jobs, binding, asset_name, rows),
            *check_tested(WORKFLOW, jobs, binding.settings.get("test_job", ""), "staged", rows),
        ]

    def check_released(source: str) -> list[str]:
        return check_tested(RELEASED_WORKFLOW, yaml.safe_load(source)["jobs"], RELEASED_JOB, "released", rows)

    checks = {
        CONFIG: lambda source: check_config(source, asset_name, triples),
        INSTALLER: lambda source: check_installer(source, asset_name, labels),
        BINDING: lambda source: check_binding(source, labels),
        SETUP: check_setup,
        WORKFLOW: check_publish,
        RELEASED_WORKFLOW: check_released,
    }
    errors = check_assets(binding, asset_name, labels)
    for path, check_source in checks.items():
        file = root / path
        if file.is_file():
            errors += check_source(file.read_text(encoding="utf-8"))
        else:
            errors.append(f"{path} does not exist")
    return errors


def main() -> int:
    """Check the repository, or the root given as the only argument."""
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else platforms.ROOT
    errors = check(root)
    for error in errors:
        print(f"::error::{error}", file=sys.stderr)
    print(f"{len(errors)} disagreements with {MATRIX}.")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
