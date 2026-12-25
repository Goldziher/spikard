"""Install the Go native library with cmd/setup the way a user does, and run a program linked to it.

usage: native_setup.py checksum ARCHIVE
       native_setup.py staged DIRECTORY
       native_setup.py released VERSION

`checksum` writes ARCHIVE.sha256, which cmd/setup requires next to every archive.
`staged` serves the archives of a directory from this machine to cmd/setup of the checkout. It then serves them with
one byte changed, which cmd/setup must refuse.
`released` gets the module of a released workspace version from the Go module proxy and the archive from the GitHub
release.

`staged` and `released` write a new Go module, run cmd/setup in it, build a program that creates and closes an App, and
run it. They need Go and a C compiler. Exits 1 when a step fails.
"""

from __future__ import annotations

import contextlib
import hashlib
import http.server
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from typing import TYPE_CHECKING

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "release"))

import platforms  # noqa: E402
import tier_versions  # noqa: E402

if TYPE_CHECKING:
    from collections.abc import Iterator

MODULE = "github.com/Goldziher/spikard/packages/go"
PACKAGE = platforms.ROOT / "packages/go"
BASE_URL = "SPIKARD_GO_NATIVE_BASE_URL"
ARCHIVES = "*.tar.gz"
CHECKSUM_SUFFIX = ".sha256"
PROGRAM_OUTPUT = "created and closed an App"
MISMATCH = "checksum mismatch"
PROGRAM = f"""package main

import (
	"fmt"
	"os"

	spikard "{MODULE}"
)

func main() {{
	app, err := spikard.NewApp()
	if err != nil {{
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}}
	app.Close()
	fmt.Println("{PROGRAM_OUTPUT}")
}}
"""


class SetupError(RuntimeError):
    """The native library cannot be installed, linked or loaded."""


def write_checksum(archive: Path) -> Path:
    """Write the checksum file of an archive in the format of sha256sum."""
    with archive.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    sidecar = archive.with_name(archive.name + CHECKSUM_SUFFIX)
    sidecar.write_text(f"{digest}  {archive.name}\n", encoding="utf-8", newline="\n")
    return sidecar


@contextlib.contextmanager
def serve(directory: Path) -> Iterator[tuple[str, list[str]]]:
    """Serve a directory on a free port. Yields its URL and the list of files requested so far."""
    requested: list[str] = []

    class Handler(http.server.SimpleHTTPRequestHandler):
        """Record each file instead of logging the request."""

        def __init__(self, *arguments: object) -> None:
            super().__init__(*arguments, directory=str(directory))

        def log_message(self, *_: object) -> None:
            """Record the name of the requested file."""
            requested.append(self.path.lstrip("/"))

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield f"http://127.0.0.1:{server.server_address[1]}", requested
        finally:
            server.shutdown()
            thread.join()


def execute(command: list[str], directory: Path, variables: dict[str, str]) -> tuple[int, str]:
    """Run a command, print what it wrote and return its status with that text."""
    program = shutil.which(command[0], path=variables.get("PATH"))
    if program is None:
        raise SetupError(f"{command[0]} is not installed")
    print(f"$ {' '.join(command)}", flush=True)
    result = subprocess.run(
        [program, *command[1:]],
        cwd=directory,
        env=variables,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    print(result.stdout, end="", flush=True)
    return result.returncode, result.stdout


def step(command: list[str], directory: Path, variables: dict[str, str]) -> str:
    """Run a command that must succeed and return what it wrote."""
    status, output = execute(command, directory, variables)
    if status:
        raise SetupError(f"{' '.join(command)} failed with exit code {status}")
    return output


def setup_command() -> list[str]:
    """The documented command; `-force` downloads again when this machine has the library already."""
    return ["go", "run", f"{MODULE}/cmd/setup", "-force"]


def write_consumer(directory: Path) -> None:
    """Write the module of a user, outside the checkout."""
    (directory / "go.mod").write_text("module example.com/consumer\n\ngo 1.27\n", encoding="utf-8")
    (directory / "main.go").write_text(PROGRAM, encoding="utf-8")


def use_checkout(directory: Path, variables: dict[str, str]) -> None:
    """Make the consumer require the module of the checkout."""
    step(["go", "mod", "edit", f"-require={MODULE}@v0.0.0", f"-replace={MODULE}={PACKAGE}"], directory, variables)


def link(directory: Path, variables: dict[str, str]) -> None:
    """Install the library, build the program and run it."""
    step(setup_command(), directory, variables)
    # Beside the DLL that cmd/setup copies on Windows. ~keep
    program = directory / ("consumer.exe" if os.name == "nt" else "consumer")
    step(["go", "build", "-o", str(program), "."], directory, variables)
    if PROGRAM_OUTPUT not in step([str(program)], directory, variables):
        raise SetupError(f"the program did not print {PROGRAM_OUTPUT!r}")


def corrupt(source: Path, target: Path) -> None:
    """Copy the archives with one byte changed, and their checksum files as they are."""
    for archive in source.glob(ARCHIVES):
        content = bytearray(archive.read_bytes())
        content[len(content) // 2] ^= 0xFF
        (target / archive.name).write_bytes(content)
        shutil.copy2(archive.with_name(archive.name + CHECKSUM_SUFFIX), target)


def require_requests(requested: list[str], archives: list[Path]) -> None:
    """Fail unless cmd/setup downloaded an archive and its checksum file from this server."""
    print(f"cmd/setup requested {', '.join(requested) or 'nothing'}")
    if not any({archive.name, archive.name + CHECKSUM_SUFFIX} <= set(requested) for archive in archives):
        raise SetupError("cmd/setup did not download an archive and its checksum file from the staged directory")


def test_staged(directory: Path) -> None:
    """Test the archives of a directory with the cmd/setup of the checkout."""
    archives = sorted(directory.glob(ARCHIVES))
    if not archives:
        raise SetupError(f"{directory} holds no {ARCHIVES}")
    with tempfile.TemporaryDirectory(prefix="spikard-go-setup-") as scratch:
        good, bad, damaged = (Path(scratch) / name for name in ("good", "bad", "damaged"))
        for path in (good, bad, damaged):
            path.mkdir()
        write_consumer(good)
        write_consumer(bad)
        with serve(directory) as (url, requested):
            variables = {**os.environ, BASE_URL: url}
            use_checkout(good, variables)
            link(good, variables)
            require_requests(requested, archives)
        corrupt(directory, damaged)
        with serve(damaged) as (url, requested):
            variables = {**os.environ, BASE_URL: url}
            use_checkout(bad, variables)
            before = sorted(bad.iterdir())
            status, output = execute(setup_command(), bad, variables)
            require_requests(requested, archives)
            if not status or MISMATCH not in output:
                raise SetupError(f"cmd/setup accepted a corrupted archive, or failed without {MISMATCH!r}")
            if sorted(bad.iterdir()) != before:
                raise SetupError("cmd/setup wrote a file although the archive was corrupted")
    print("cmd/setup installed the staged library and refused a corrupted one")


def test_released(version: str) -> None:
    """Test a released version with nothing from the checkout."""
    if not platforms.VERSION.fullmatch(version):
        raise SetupError(f"the version must look like 1.2.3 or 1.2.3-rc.4, not {version}")
    published = tier_versions.published_versions(version)["go"]
    variables = {name: value for name, value in os.environ.items() if name != BASE_URL}
    with tempfile.TemporaryDirectory(prefix="spikard-go-setup-") as scratch:
        directory = Path(scratch)
        write_consumer(directory)
        step(["go", "get", f"{MODULE}@v{published}"], directory, variables)
        link(directory, variables)
    print(f"cmd/setup of {MODULE}@v{published} installed the released library")


def main(argv: list[str]) -> int:
    """Run one command."""
    commands = {
        "checksum": lambda value: print(f"wrote {write_checksum(Path(value))}"),
        "staged": lambda value: test_staged(Path(value).resolve()),
        "released": test_released,
    }
    if len(argv) != 2 or argv[0] not in commands:
        print(f"usage: native_setup.py {{{','.join(commands)}}} VALUE", file=sys.stderr)
        return 2
    for stream in (sys.stdout, sys.stderr):
        # A Windows runner writes cp1252 to a pipe, which cannot hold every character of an error message. ~keep
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    try:
        commands[argv[0]](argv[1])
    except (SetupError, tier_versions.TierError, OSError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
