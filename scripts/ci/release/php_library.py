"""Build the PHP library package from packages/php, and push it to its read-only repository (ADR 0045).

usage: php_library.py build 1.2.3 DIRECTORY
       php_library.py push 1.2.3 REMOTE

`build` writes the package of one release to a directory that does not exist or is empty: `src/`, the licence, a README
and a manifest that requires the extension at the same version.
`push` builds that package, commits it on the `main` branch of REMOTE and tags the commit `v1.2.3`. A tag that exists
must hold the same files; it is never moved. So a release can run the command again after a failure.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import platforms

SOURCE = "packages/php"
LIBRARY = "goldziher/spikard-app"
EXTENSION = "goldziher/spikard"
BRANCH = "main"
# The fields of packages/php/composer.json that mean something in an installed package. ~keep
KEPT = ("description", "license", "keywords")
AUTHOR = ("github-actions[bot]", "41898282+github-actions[bot]@users.noreply.github.com")

README = """# Spikard PHP library

The class `Spikard\\App` of [Spikard](https://github.com/Goldziher/spikard).

This repository is a read-only copy of `packages/php`, written by each release. Report issues and send pull requests to
[Goldziher/spikard](https://github.com/Goldziher/spikard).

```bash
pie install {extension}
composer require {library}
```
"""


class LibraryError(Exception):
    """The package cannot be built or pushed."""


def manifest(source: dict, version: str) -> dict:
    """The manifest of the published library, from the manifest of packages/php."""
    requirements = dict(source["require"])
    if "ext-spikard_php" not in requirements:
        raise LibraryError(f"{SOURCE}/composer.json does not require ext-spikard_php")
    # ~keep The class and the extension are one API, so only the same version of both can be installed.
    requirements["ext-spikard_php"] = version
    return {
        "name": LIBRARY,
        **{key: source[key] for key in KEPT if key in source},
        "type": "library",
        "require": requirements,
        "autoload": source["autoload"],
    }


def build(root: Path, version: str, destination: Path) -> None:
    """Write the package of one release."""
    if destination.exists() and any(destination.iterdir()):
        raise LibraryError(f"{destination} is not empty")
    source = root / SOURCE
    package = manifest(json.loads((source / "composer.json").read_text(encoding="utf-8")), version)
    shutil.copytree(source / "src", destination / "src")
    shutil.copyfile(source / "LICENSE", destination / "LICENSE")
    (destination / "composer.json").write_text(json.dumps(package, indent=2) + "\n", encoding="utf-8")
    (destination / "README.md").write_text(README.format(extension=EXTENSION, library=LIBRARY), encoding="utf-8")


def git(directory: Path, *arguments: str) -> str:
    """Run git in a directory and return what it prints."""
    command = ["git", "-C", str(directory), *arguments]
    result = subprocess.run(command, stdout=subprocess.PIPE, text=True, check=False)
    if result.returncode:
        raise LibraryError(f"git {arguments[0]} failed")
    return result.stdout.strip()


def push(root: Path, version: str, remote: str) -> str:
    """Commit and tag the package of one release in the remote repository, and say what happened."""
    tag = f"v{version}"
    with tempfile.TemporaryDirectory() as temporary:
        checkout = Path(temporary) / "checkout"
        git(Path(temporary), "clone", "--quiet", remote, str(checkout))
        git(checkout, "config", "core.autocrlf", "false")
        if git(checkout, "ls-remote", "--heads", "origin", BRANCH):
            git(checkout, "checkout", "--quiet", BRANCH)
        else:
            git(checkout, "checkout", "--quiet", "--orphan", BRANCH)
        git(checkout, "rm", "-r", "-f", "--quiet", "--ignore-unmatch", ".")
        package = Path(temporary) / "package"
        build(root, version, package)
        shutil.copytree(package, checkout, dirs_exist_ok=True)
        git(checkout, "add", "--all", "--force")
        if git(checkout, "tag", "--list", tag):
            if git(checkout, "write-tree") != git(checkout, "rev-parse", f"{tag}^{{tree}}"):
                raise LibraryError(f"{tag} exists with other files, and a published tag is never moved")
            return f"{tag} is already published"
        name, email = AUTHOR
        identity = ("-c", f"user.name={name}", "-c", f"user.email={email}", "-c", "commit.gpgsign=false")
        git(checkout, *identity, "commit", "--quiet", "--allow-empty", "-m", f"chore(release): {tag}")
        git(checkout, "-c", "tag.gpgsign=false", "tag", tag)
        git(checkout, "push", "--quiet", "--atomic", "origin", f"HEAD:refs/heads/{BRANCH}", f"refs/tags/{tag}")
    return f"published {tag}"


def main(argv: list[str]) -> int:
    """Run one command."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("build", "push"))
    parser.add_argument("version")
    parser.add_argument("target", help="the directory to write, or the repository to push to")
    arguments = parser.parse_args(argv)
    try:
        if arguments.command == "build":
            build(platforms.ROOT, arguments.version, Path(arguments.target))
            print(f"wrote {LIBRARY} {arguments.version} to {arguments.target}")
        else:
            print(push(platforms.ROOT, arguments.version, arguments.target))
    except LibraryError as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
