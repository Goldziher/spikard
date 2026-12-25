#!/usr/bin/env python3
"""Compare every place that names the Go native library archives with [go_native].

`[go_native]` in spikard-http.toml lists the archive name and the targets. The generated installer
and link flags, the release workflow that builds the archives, and platforms.toml, whose assets are the
files of the GitHub release, must match it.
"""

from __future__ import annotations

import re
import sys
import tomllib
from fnmatch import fnmatch
from pathlib import Path

CONFIG = "spikard-http.toml"
INSTALLER = "packages/go/cmd/setup/native_assets.go"
BINDING = "packages/go/binding.go"
WORKFLOW = ".github/workflows/publish.yaml"
PLATFORMS = "platforms.toml"
BUILD_JOB = "build-go-ffi"
CHECKSUM_SUFFIX = ".sha256"
BUILD_OUTPUT = "dist/go"
EXAMPLE_VERSION = "1.2.3"

COMMENT = re.compile(r"(?:^|(?<=\s))#.*$", re.MULTILINE)
# A redirection or `tee` into a checksum file; reading or deleting one does not count.
CHECKSUM_WRITE = re.compile(rf"(?:>\s*|\btee\s+(?:-a\s+)?)\S*{re.escape(CHECKSUM_SUFFIX)}(?![\w.])")

OPERATING_SYSTEMS = {"linux": "linux", "apple": "macos", "windows": "windows"}


def platform_label(triple: str) -> str:
    """Return alef's Go platform label for a Rust target triple."""
    arch = triple.split("-", 1)[0]
    system = next((label for key, label in OPERATING_SYSTEMS.items() if key in triple), None)
    if system is None:
        message = f"no Go platform label for target {triple}"
        raise ValueError(message)
    if system == "macos" and arch == "aarch64":
        arch = "arm64"
    return f"{system}-{arch}{'-musl' if triple.endswith('-musl') else ''}"


def workflow_job(workflow: str, name: str) -> str:
    """Return the YAML text of one job without comments, or an empty string."""
    match = re.search(rf"^  {re.escape(name)}:\n((?:(?:   .*)?\n)+)", workflow, re.MULTILINE)
    return COMMENT.sub("", match[1]) if match else ""


def job_steps(job: str) -> list[str]:
    """Split a job into the text of its steps."""
    steps = re.split(r"^    steps:\n", job, maxsplit=1, flags=re.MULTILINE)[-1]
    return re.split(r"^(?=      - )", steps, flags=re.MULTILINE)[1:]


def step_lines(step: str, key: str) -> list[str]:
    """Return the lines of a key's plain or block scalar in one step."""
    found = re.search(rf"^(?P<indent> +(?:- )?){key}:[ ]*(?P<value>.*)\n", step, re.MULTILINE)
    if not found:
        return []
    if not re.fullmatch(r"[|>][+-]?\s*", found["value"]):
        return [found["value"].strip().strip("'\"")]
    lines = []
    for line in step[found.end() :].splitlines():
        if line.strip() and len(line) - len(line.lstrip()) <= len(found["indent"]):
            break
        lines.append(line.strip())
    return [line for line in lines if line]


def build_artifacts(steps: list[str]) -> tuple[bool, list[str]]:
    """Return whether a step writes checksum files before the upload, and the uploaded paths."""
    written = False
    for step in steps:
        if "actions/upload-artifact@" in step:
            return written, step_lines(step, "path")
        written = written or any(CHECKSUM_WRITE.search(line) for line in step_lines(step, "run"))
    return written, []


def matches(file: str, patterns: list[str]) -> bool:
    """Report whether a pattern selects the file and no `!` pattern excludes it."""
    excluded = any(fnmatch(file, pattern[1:]) for pattern in patterns if pattern.startswith("!"))
    return not excluded and any(fnmatch(file, pattern) for pattern in patterns)


def compare(label: str, found: object, expected: object) -> list[str]:
    """Print one comparison and return a message when it differs."""
    print(f"{label}: {found}")
    return [] if found == expected else [f"{label}: found {found}, expected {expected}"]


def check_installer(source: str, asset_name: str, platforms: list[str]) -> list[str]:
    """Check the archive name and platforms compiled into cmd/setup."""
    name = re.search(r'^const assetNameTemplate = "(.*)"$', source, re.MULTILINE)
    listed = re.search(r"^var publishedPlatforms = \[\]string\{\n(.*?)^\}", source, re.MULTILINE | re.DOTALL)
    return [
        *compare(f"{INSTALLER} name", name[1] if name else None, asset_name),
        *compare(
            f"{INSTALLER} platforms",
            sorted(re.findall(r'"(.*?)"', listed[1])) if listed else [],
            platforms,
        ),
    ]


def check_binding(source: str, platforms: list[str]) -> list[str]:
    """Check that the cgo link flags cover the published platforms and no others."""
    linked = re.findall(r"^#cgo \S+ LDFLAGS: -L\$\{SRCDIR\}/\.lib/(\S+)", source, re.MULTILINE)
    # cgo constraints cannot tell musl from glibc, so both use one link-flag line.
    expected = sorted({platform.removesuffix("-musl") for platform in platforms})
    return compare(f"{BINDING} link flags", sorted(linked), expected)


def check_workflow(source: str, asset_name: str, targets: list[str]) -> list[str]:
    """Check the build matrix, the archive name and the files the build job uploads."""
    build = workflow_job(source, BUILD_JOB)
    matrix = sorted(re.findall(r"platform: ([\w-]+), target: ([\w-]+)", build))
    name = re.search(r"archive-name: (.+)", build)
    template = name[1].strip() if name else ""
    template = re.sub(r"\$\{\{[^}]*\bversion\s*\}\}", "{version}", template)
    template = re.sub(r"\$\{\{\s*matrix\.platform\s*\}\}", "{platform}", template)
    errors = [
        *compare(f"{WORKFLOW} matrix", matrix, sorted((platform_label(target), target) for target in targets)),
        *compare(f"{WORKFLOW} archive name", template, asset_name),
    ]
    written, artifacts = build_artifacts(job_steps(build))
    errors += compare(f"{WORKFLOW} {BUILD_JOB} writes a {CHECKSUM_SUFFIX} file before upload", written, expected=True)
    for target in targets:
        archive = asset_name.format(version=EXAMPLE_VERSION, platform=platform_label(target))
        for file in (archive, archive + CHECKSUM_SUFFIX):
            built = f"{BUILD_OUTPUT}/{file}"
            errors += compare(f"{WORKFLOW} {BUILD_JOB} uploads {built}", matches(built, artifacts), expected=True)
    return errors


def check_platforms(source: str, asset_name: str, targets: list[str]) -> list[str]:
    """Check the archives and checksum files a release must hold, and the platform names in them."""
    data = tomllib.loads(source)
    archive = asset_name.replace("{platform}", "{native}")
    names = {target: data.get("targets", {}).get(target, {}).get("names", {}).get("native") for target in targets}
    return [
        *compare(
            f"{PLATFORMS} assets",
            sorted(data.get("bindings", {}).get("go", {}).get("assets", [])),
            [archive, archive + CHECKSUM_SUFFIX],
        ),
        *compare(f"{PLATFORMS} native names", names, {target: platform_label(target) for target in targets}),
    ]


def check(root: Path) -> list[str]:
    """Return one message per disagreement with [go_native]."""
    config = tomllib.loads((root / CONFIG).read_text(encoding="utf-8")).get("go_native", {})
    asset_name = config.get("asset_name", "")
    targets = config.get("targets", [])
    if not asset_name or not targets:
        return [f"{CONFIG}: [go_native] must set asset_name and at least one target"]
    platforms = sorted(platform_label(target) for target in targets)
    print(f"{CONFIG}: {asset_name} for {platforms}")
    checks = {
        INSTALLER: lambda source: check_installer(source, asset_name, platforms),
        BINDING: lambda source: check_binding(source, platforms),
        WORKFLOW: lambda source: check_workflow(source, asset_name, targets),
        PLATFORMS: lambda source: check_platforms(source, asset_name, targets),
    }
    errors: list[str] = []
    for path, check_source in checks.items():
        file = root / path
        if file.is_file():
            errors += check_source(file.read_text(encoding="utf-8"))
        else:
            errors.append(f"{path} does not exist")
    return errors


def main() -> int:
    """Check the repository, or the root given as the only argument."""
    root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[3]
    errors = check(root)
    for error in errors:
        print(f"error: {error}")
    print(f"{len(errors)} disagreements with [go_native].")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
