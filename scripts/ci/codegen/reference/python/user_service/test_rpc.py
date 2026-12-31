"""The generated dispatcher of `user_service.json`, served by the package."""

# A test of a generated project, which calls its own server on the loopback interface.
# ruff: noqa: D103, PERF203, PLC0415, S101, S310

from __future__ import annotations

import json
import socket
import time
from threading import Thread
from urllib.request import Request, urlopen

import pytest
from spikard import ServerConfig

STARTUP_SECONDS = 30
USER_ID = "550e8400-e29b-41d4-a716-446655440000"


@pytest.fixture(scope="module")
def url() -> str:
    """The URL of the application, which runs in a thread and ends with the process."""
    with socket.create_server(("127.0.0.1", 0)) as server:
        port: int = server.getsockname()[1]
    from .handlers import app

    app.config(ServerConfig(port=port))
    application = Thread(target=app.run, daemon=True)
    application.start()
    deadline = time.monotonic() + STARTUP_SECONDS
    while application.is_alive() and time.monotonic() < deadline:
        try:
            socket.create_connection(("127.0.0.1", port), timeout=1).close()
        except OSError:
            time.sleep(0.05)
        else:
            return f"http://127.0.0.1:{port}/rpc"
    pytest.fail("the application does not accept connections")


def send(url: str, message: object) -> tuple[int, bytes]:
    request = Request(url, data=json.dumps(message).encode(), headers={"content-type": "application/json"})
    with urlopen(request, timeout=10) as response:
        return response.status, response.read()


def call(url: str, method: str, params: object) -> dict[str, object]:
    status, body = send(url, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    assert status == 200
    answer: dict[str, object] = json.loads(body)
    return answer


def error_code(answer: dict[str, object]) -> object:
    error = answer["error"]
    assert isinstance(error, dict)
    return error["code"]


def test_result(url: str) -> None:
    result = call(url, "users.getById", {"userId": USER_ID})["result"]
    assert isinstance(result, dict)
    assert (result["id"], result["name"]) == (USER_ID, "Ada")


def test_errors(url: str) -> None:
    unknown = {"userId": "00000000-0000-4000-8000-000000000001"}
    assert error_code(call(url, "users.getById", unknown)) == -32001
    assert error_code(call(url, "users.getById", {})) == -32602
    assert error_code(call(url, "users.missing", {})) == -32601


def test_location(url: str) -> None:
    # The server ignores "user.email", which reads like the path to the value that it refuses.
    user = {"name": "Ada", "email": 123, "password": "abcdefgh1"}
    error = call(url, "users.create", {"user": user, "user.email": "unrelated"})["error"]
    assert isinstance(error, dict)
    assert error["data"]["errors"][0]["loc"] == ["body", "user", "email"]


def test_notification(url: str) -> None:
    notification = {"jsonrpc": "2.0", "method": "users.getById", "params": {"userId": USER_ID}}
    assert send(url, notification) == (204, b"")
