"""Run an example on a free port and call it over HTTP."""

from __future__ import annotations

import http.client
import json
import os
import socket
import subprocess
import sys
import time
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, Self

import pytest

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator, Mapping
    from pathlib import Path

STARTUP_SECONDS = 30.0
POLL_SECONDS = 0.05
REQUEST_SECONDS = 20.0
STOP_SECONDS = 10.0


@dataclass(frozen=True)
class Reply:
    """The parts of a response that the tests check."""

    status: int
    headers: Mapping[str, str]
    text: str

    def json(self) -> Any:
        """Parse the body as JSON."""
        return json.loads(self.text)


class ExampleServer:
    """A running example. Leaving the context stops the process."""

    def __init__(self, app: Path, env: Mapping[str, str]) -> None:
        """Start `app` on a free port."""
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            self.port: int = probe.getsockname()[1]
        self._process = subprocess.Popen(
            [sys.executable, str(app)],
            env={**os.environ, **env, "SPIKARD_SERVER_PORT": str(self.port)},
        )

    def __enter__(self) -> Self:
        """Wait until the server accepts a connection."""
        try:
            self._wait_until_ready()
        except BaseException:
            self._stop()
            raise
        return self

    def __exit__(self, *_: object) -> None:
        """Stop the process."""
        self._stop()

    def request(
        self, method: str, path: str, *, body: str | None = None, headers: Mapping[str, str] | None = None
    ) -> Reply:
        """Send one request and read the whole response."""
        sent = dict(headers or {})
        if body is not None:
            sent.setdefault("content-type", "application/json")
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=REQUEST_SECONDS)
        try:
            connection.request(method, path, body=body, headers=sent)
            response = connection.getresponse()
            received = {name.lower(): value for name, value in response.getheaders()}
            return Reply(response.status, received, response.read().decode())
        finally:
            connection.close()

    def _wait_until_ready(self) -> None:
        deadline = time.monotonic() + STARTUP_SECONDS
        while time.monotonic() < deadline:
            status = self._process.poll()
            if status is not None:
                raise RuntimeError(f"the example exited with {status} before it was ready")
            try:
                socket.create_connection(("127.0.0.1", self.port), timeout=1).close()
            except OSError:
                time.sleep(POLL_SECONDS)
            else:
                return
        raise RuntimeError("the example did not start in time")

    def _stop(self) -> None:
        self._process.terminate()
        try:
            self._process.wait(STOP_SECONDS)
        except subprocess.TimeoutExpired:
            self._process.kill()
            self._process.wait()


@pytest.fixture
def app_path(request: pytest.FixtureRequest) -> Path:
    """Return the `app.py` of the example that the test belongs to."""
    return request.path.parent.parent / "app.py"


@pytest.fixture
def start(app_path: Path) -> Iterator[Callable[..., ExampleServer]]:
    """Start the example, with extra environment variables as keyword arguments."""
    servers: list[ExampleServer] = []

    def start_server(**env: str) -> ExampleServer:
        server = ExampleServer(app_path, env).__enter__()
        servers.append(server)
        return server

    yield start_server
    for server in servers:
        server.__exit__()
