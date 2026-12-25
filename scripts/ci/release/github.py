"""Create refs and the GitHub release once, and download the prepared Swift bundle.

usage: github.py ref refs/tags/packages/go/v1.2.3 COMMIT
       github.py release DIRECTORY
       github.py swift-bundle swift-bundle-1.2.3-SHA256 DIRECTORY
       github.py gated-run RUN_ID

`ref` creates a git ref. A ref that exists must point at the same commit; it is never moved.
`release` creates the release of TAG with every file of the directory. Its text is the section of the version in
CHANGELOG.md. It stays a draft until every file is attached and GitHub returns that text.
`swift-bundle` downloads the workflow artifact of publish-prepare.yaml and verifies the attestation of its files.
`gated-run` fails unless the run is the release of VERSION: publish.yaml, started by the push of the tag and commit this
workflow runs on, and its gate job succeeded.

Every command can be run again after a failure. Environment: GH_TOKEN and GH_REPO; `release` also reads TAG,
PRERELEASE (true or false), and `gated-run` reads VERSION, GITHUB_REF and GITHUB_SHA.
"""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import zipfile
from pathlib import Path

import changelog
import platforms
import release_manifest
import swift_bundle

PUBLISH_WORKFLOW = ".github/workflows/publish.yaml"
GATE_NAME = "Check that every artifact exists"


class GitHubError(Exception):
    """The command cannot be completed."""


def gh(*arguments: str) -> bytes:
    """Run the GitHub CLI and return what it prints."""
    command = ["gh", *arguments]
    result = subprocess.run(command, stdout=subprocess.PIPE, check=False)
    if result.returncode:
        raise GitHubError(f"gh {arguments[0]} {arguments[1]} failed")
    return result.stdout


def environment(name: str) -> str:
    """A variable that must have a value."""
    value = os.environ.get(name, "")
    if not value:
        raise GitHubError(f"{name} is not set")
    return value


def api_list(path: str) -> list[dict]:
    """Every item of a paginated list."""
    pages = json.loads(gh("api", "--paginate", "--slurp", f"repos/{environment('GH_REPO')}/{path}"))
    return [item for page in pages for item in page]


def create_ref(ref: str, commit: str) -> str:
    """Create a ref, or confirm that it already points at the commit."""
    # An unknown ref gives an empty list, so a failed request is not mistaken for a missing ref. ~keep
    found = [item for item in api_list(f"git/matching-refs/{ref.removeprefix('refs/')}") if item["ref"] == ref]
    if not found:
        gh("api", f"repos/{environment('GH_REPO')}/git/refs", "-f", f"ref={ref}", "-f", f"sha={commit}")
        return f"created {ref} at {commit}"
    existing = found[0]["object"]["sha"]
    if existing != commit:
        message = f"{ref} already points at {existing}, not at {commit}. Refs are never moved: release a new version."
        raise GitHubError(message)
    return f"{ref} already points at {commit}"


def create_release(directory: Path) -> str:
    """Create the release as a draft, attach every file, and make it public."""
    tag, prerelease = environment("TAG"), environment("PRERELEASE")
    notes = changelog.release_notes(platforms.ROOT, tag.removeprefix("v"))
    files = sorted(str(path) for path in directory.iterdir())
    if not files:
        raise GitHubError(f"{directory} holds no files")
    # A re-run finds the draft of the failed attempt, or a release that is already public. ~keep
    found = [release["draft"] for release in api_list("releases?per_page=100") if release["tag_name"] == tag]
    if False in found:
        return f"{tag} is already released"
    if found:
        gh("release", "edit", tag, "--notes", notes)
    else:
        options = ["--verify-tag", "--draft", f"--prerelease={prerelease}"]
        gh("release", "create", tag, *options, "--title", tag, "--notes", notes)
    gh("release", "upload", tag, *files, "--clobber")
    body = json.loads(gh("release", "view", tag, "--json", "body"))["body"]
    if body.splitlines() != notes.splitlines():
        raise GitHubError(f"the text of the draft {tag} is not the section of {changelog.CHANGELOG}")
    gh("release", "edit", tag, "--draft=false", f"--prerelease={prerelease}")
    return f"released {tag} with {len(files)} files"


def fetch_swift_bundle(name: str, directory: Path) -> str:
    """Download the newest artifact with the name and verify the attestation of the bundle in it."""
    repository = environment("GH_REPO")
    answer = json.loads(gh("api", f"repos/{repository}/actions/artifacts?name={name}&per_page=100"))
    artifacts = [artifact["id"] for artifact in answer["artifacts"] if not artifact["expired"]]
    if not artifacts:
        message = f"no artifact named {name} exists, or it expired. Run publish-prepare.yaml and pin the new checksum."
        raise GitHubError(message)
    archive = gh("api", f"repos/{repository}/actions/artifacts/{max(artifacts)}/zip")
    directory.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(io.BytesIO(archive)) as content:
        content.extractall(directory)
    workflow = f"{repository}/.github/workflows/publish-prepare.yaml"
    files = [str(directory / name) for name in (release_manifest.SWIFT_BUNDLE, swift_bundle.RECORD)]
    for file in files:
        gh("attestation", "verify", file, "--repo", repository, "--signer-workflow", workflow)
    return f"downloaded and verified {' and '.join(files)}"


def check_gated_run(run_id: str) -> str:
    """Confirm that the artifacts of a run are the ones this release may publish."""
    if not run_id.isdecimal():
        raise GitHubError(f"not a run ID: {run_id!r}")
    tag, ref = f"v{environment('VERSION')}", environment("GITHUB_REF")
    if ref != f"refs/tags/{tag}":
        raise GitHubError(f"this workflow must run on the tag {tag}, not on {ref}")
    path = f"repos/{environment('GH_REPO')}/actions/runs/{run_id}"
    run = json.loads(gh("api", path))
    # GitHub's documentation shows the path with the ref appended. ~keep
    run["path"] = run["path"].partition("@")[0]
    expected = {
        "path": PUBLISH_WORKFLOW,
        "event": "push",
        "head_branch": tag,
        "head_sha": environment("GITHUB_SHA"),
    }
    wrong = [f"{key} is {run[key]}, not {value}" for key, value in expected.items() if run[key] != value]
    if wrong:
        raise GitHubError(f"run {run_id} is not the release of {tag}: {'; '.join(wrong)}")
    pages = json.loads(gh("api", "--paginate", "--slurp", f"{path}/jobs?filter=all&per_page=100"))
    gates = [job for page in pages for job in page["jobs"] if job["name"] == GATE_NAME]
    # A re-run adds an attempt, and the artifacts are those of the newest one. ~keep
    conclusion = max(gates, key=lambda job: job["run_attempt"])["conclusion"] if gates else "missing"
    if conclusion != "success":
        raise GitHubError(f"the job {GATE_NAME!r} of run {run_id} is {conclusion}, not success")
    return f"run {run_id} is the release of {tag} and passed the gate"


def main(argv: list[str]) -> int:
    """Run one command."""
    try:
        match argv:
            case ["ref", ref, commit]:
                message = create_ref(ref, commit)
            case ["release", directory]:
                message = create_release(Path(directory))
            case ["swift-bundle", name, directory]:
                message = fetch_swift_bundle(name, Path(directory))
            case ["gated-run", run_id]:
                message = check_gated_run(run_id)
            case _:
                raise GitHubError(f"unknown command: {' '.join(argv)}")
    except (GitHubError, changelog.ChangelogError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    print(message)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
