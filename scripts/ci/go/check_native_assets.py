#!/usr/bin/env python3
"""Compare every place that names the Go native library archives with [go_native].

`[go_native]` in spikard-http.toml lists the archive name and the targets. The generated installer
and link flags, and the release workflow that builds and uploads the archives, must match it.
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
BUILD_JOB = "build-go-ffi"
UPLOAD_JOB = "upload-release-assets"
CHECKSUM_SUFFIX = ".sha256"
EXAMPLE_VERSION = "1.2.3"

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
    """Return the YAML text of one job, or an empty string."""
    match = re.search(rf"^  {re.escape(name)}:\n((?:(?:   .*)?\n)+)", workflow, re.MULTILINE)
    return match[1] if match else ""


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
    """Check the build matrix, the archive name and the upload of archives and checksums."""
    build = workflow_job(source, BUILD_JOB)
    upload = workflow_job(source, UPLOAD_JOB)
    matrix = sorted(re.findall(r"platform: ([\w-]+), target: ([\w-]+)", build))
    name = re.search(r"archive-name: (.+)", build)
    template = name[1].strip() if name else ""
    template = re.sub(r"\$\{\{[^}]*\bversion\s*\}\}", "{version}", template)
    template = re.sub(r"\$\{\{\s*matrix\.platform\s*\}\}", "{platform}", template)
    errors = [
        *compare(f"{WORKFLOW} matrix", matrix, sorted((platform_label(target), target) for target in targets)),
        *compare(f"{WORKFLOW} archive name", template, asset_name),
        *compare(f"{WORKFLOW} {BUILD_JOB} handles {CHECKSUM_SUFFIX}", CHECKSUM_SUFFIX in build, expected=True),
    ]
    patterns = [line.strip() for line in upload.splitlines() if "*" in line]
    for target in targets:
        archive = asset_name.format(version=EXAMPLE_VERSION, platform=platform_label(target))
        for file in (archive, archive + CHECKSUM_SUFFIX):
            uploaded = any(fnmatch(file, pattern) for pattern in patterns)
            errors += compare(f"{WORKFLOW} uploads {file}", uploaded, expected=True)
    return errors


def check(root: Path) -> list[str]:
    """Return one message per disagreement with [go_native]."""
    config = tomllib.loads((root / CONFIG).read_text(encoding="utf-8")).get("go_native", {})
    asset_name = config.get("asset_name", "")
    targets = config.get("targets", [])
    if not asset_name or not targets:
        return [f"{CONFIG}: [go_native] must set asset_name and at least one target"]
    platforms = sorted(platform_label(target) for target in targets)
    print(f"{CONFIG}: {asset_name} for {platforms}")
    sources = {}
    for path in (INSTALLER, BINDING, WORKFLOW):
        file = root / path
        if not file.is_file():
            return [f"{path} does not exist"]
        sources[path] = file.read_text(encoding="utf-8")
    return [
        *check_installer(sources[INSTALLER], asset_name, platforms),
        *check_binding(sources[BINDING], platforms),
        *check_workflow(sources[WORKFLOW], asset_name, targets),
    ]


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
