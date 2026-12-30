"""Async handlers run on the event loop of the application, sync handlers on a bounded number of threads."""

import asyncio
import contextlib
import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from pathlib import Path
from typing import Any

import pytest

from spikard import App, _spikard

SERVER = Path(__file__).with_name("concurrency_server.py")
STARTUP_ATTEMPTS = 60
STARTUP_DELAY_SECONDS = 0.25
CONCURRENT_REQUESTS = 100
# One request after the other takes 10 seconds.
CONCURRENT_LIMIT_SECONDS = 5
# One thread for each waiting request would be 100. The runtime itself has one worker thread for each CPU.
THREAD_LIMIT_BESIDES_CPUS = 60

Fetch = Callable[[str], tuple[int, Any]]


@contextlib.contextmanager
def running_server() -> Iterator[tuple[subprocess.Popen[bytes], int]]:
    """Start the application and yield its process and port."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    env = {name: value for name, value in os.environ.items() if name != "SPIKARD_SERVER_PORT"}
    server = subprocess.Popen([sys.executable, str(SERVER), str(port)], env=env)
    try:
        for _ in range(STARTUP_ATTEMPTS):
            assert server.poll() is None, "the server exited before it accepted a connection"
            try:
                socket.create_connection(("127.0.0.1", port), timeout=1).close()
                break
            except OSError:
                time.sleep(STARTUP_DELAY_SECONDS)
        else:
            pytest.fail(f"no server on port {port}")
        yield server, port
    finally:
        server.kill()
        server.wait()


def get(port: int, path: str) -> tuple[int, Any]:
    """Send a GET request and return the status and the JSON body."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=20) as response:
            return response.status, json.loads(response.read() or b"null")
    except urllib.error.HTTPError as error:
        with error:
            return error.code, None


@pytest.fixture(scope="module")
def port() -> Iterator[int]:
    """Return the port of a server that the tests of this module share."""
    with running_server() as (_, port):
        yield port


@pytest.fixture(scope="module")
def fetch(port: int) -> Fetch:
    """Return a function that sends a GET request to the shared server."""
    return partial(get, port)


def wait_until_listed(fetch: Fetch, name: str, state: str) -> None:
    """Wait until ``/waiting`` lists the handler ``name`` as ``started`` or ``cancelled``."""
    for _ in range(50):
        status, body = fetch("/waiting")
        assert status == 200
        if name in body[state]:
            return
        time.sleep(0.1)
    pytest.fail(f"the handler {name} is not {state}")


def test_a_handler_uses_a_queue_that_a_startup_callback_bound_to_its_loop(fetch: Fetch) -> None:
    assert fetch("/double/21") == (200, {"result": 42})


def test_an_async_handler_runs_on_the_loop_the_app_exposes(fetch: Fetch) -> None:
    assert fetch("/where") == (200, {"thread": "spikard-loop", "on_app_loop": True})


def test_waiting_async_handlers_run_together_without_a_thread_each(fetch: Fetch) -> None:
    cpus = fetch("/cpus")[1]["cpus"]
    with ThreadPoolExecutor(CONCURRENT_REQUESTS) as clients:
        started = time.monotonic()
        replies = list(clients.map(fetch, ["/wait"] * CONCURRENT_REQUESTS))
        elapsed = time.monotonic() - started

    assert [status for status, _ in replies] == [200] * CONCURRENT_REQUESTS
    assert elapsed < CONCURRENT_LIMIT_SECONDS
    if sys.platform == "linux":
        assert max(body["threads"] for _, body in replies) < cpus + THREAD_LIMIT_BESIDES_CPUS


def test_sync_handlers_are_bounded_and_do_not_delay_async_ones(fetch: Fetch) -> None:
    with ThreadPoolExecutor(6) as clients:
        blocked = [clients.submit(fetch, "/block") for _ in range(6)]
        time.sleep(0.2)
        assert fetch("/where")[0] == 200
        assert not all(reply.done() for reply in blocked), "the async request waited for the sync ones"
        replies = [reply.result() for reply in blocked]

    assert [status for status, _ in replies] == [200] * 6
    assert max(body["peak"] for _, body in replies) == 2


def test_a_timeout_cancels_the_task_of_the_handler(fetch: Fetch) -> None:
    assert fetch("/until-timeout")[0] == 408
    wait_until_listed(fetch, "timeout", "cancelled")


def test_a_client_that_disconnects_cancels_the_task_of_the_handler(fetch: Fetch, port: int) -> None:
    with socket.create_connection(("127.0.0.1", port), timeout=20) as client:
        client.sendall(b"GET /until-disconnect HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        # A task that is cancelled before its first step never enters the handler. ~keep
        wait_until_listed(fetch, "disconnect", "started")
        assert "disconnect" not in fetch("/waiting")[1]["cancelled"]
    wait_until_listed(fetch, "disconnect", "cancelled")


@pytest.mark.parametrize("kind", ["async", "sync"])
def test_an_exception_is_converted_to_text_on_the_thread_of_its_handler(fetch: Fetch, kind: str) -> None:
    assert fetch(f"/raise-{kind}")[0] == 500
    status, raised = fetch("/raised")
    assert status == 200
    assert raised[kind]["converted_on"] == raised[kind]["raised_on"]


def test_sys_exit_in_a_handler_fails_its_request_only(fetch: Fetch) -> None:
    assert fetch("/exit")[0] == 500
    assert fetch("/where")[0] == 200


@pytest.mark.skipif(sys.platform == "win32", reason="SIGTERM ends a Windows process at once, with another exit code")
def test_the_server_stops_when_a_task_ends_the_loop() -> None:
    with running_server() as (server, port):
        get(port, "/end-loop")
        assert server.wait(timeout=20) == 7


def test_run_raises_the_exception_that_ended_the_loop(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    app = App()
    tasks: list[asyncio.Task[None]] = []
    signals: list[int] = []
    signalled = threading.Event()

    async def leave() -> None:
        sys.exit(7)

    @app.on_startup
    def start_task() -> None:
        tasks.append(app.loop.create_task(leave()))

    def record_signal(number: int) -> None:
        signals.append(number)
        signalled.set()

    monkeypatch.setattr(signal, "raise_signal", record_signal)
    monkeypatch.setattr(_spikard, "app_run", lambda *_arguments: signalled.wait(20))
    with pytest.raises(SystemExit) as raised:
        app.run()

    assert raised.value.code == 7
    assert signals == [signal.SIGTERM]
    assert [record.message for record in caplog.records if record.name == "spikard._internal.runtime"] == [
        "the event loop of the application ended, stopping the server"
    ]


def test_startup_callbacks_run_in_order_on_the_loop_before_the_server(monkeypatch: pytest.MonkeyPatch) -> None:
    app = App()
    seen: list[tuple[str, bool, str]] = []

    def record(name: str) -> None:
        seen.append((name, asyncio.get_running_loop() is app.loop, threading.current_thread().name))

    @app.on_startup
    async def first() -> None:
        await asyncio.sleep(0)
        record("first")

    @app.on_startup
    def second() -> None:
        record("second")

    def serve(_registrations: object, _config_json: object, runtime: Any) -> None:
        seen.append(("serve", runtime.loop is app.loop and app.loop.is_running(), threading.current_thread().name))

    monkeypatch.setattr(_spikard, "app_run", serve)
    app.run()

    assert seen == [
        ("first", True, "spikard-loop"),
        ("second", True, "spikard-loop"),
        ("serve", True, threading.current_thread().name),
    ]


def test_an_exception_in_a_startup_callback_leaves_run_and_the_server_does_not_start(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    calls: list[str] = []
    app = App()

    @app.on_startup
    async def connect() -> None:
        raise ConnectionError("no database")

    @app.on_startup
    def later() -> None:
        calls.append("later")

    monkeypatch.setattr(_spikard, "app_run", lambda *_arguments: calls.append("server"))
    with pytest.raises(ConnectionError, match=r"^no database$"):
        app.run()
    assert calls == []
    assert "spikard-loop" not in [thread.name for thread in threading.enumerate()]


def test_the_loop_exists_only_while_the_app_runs(monkeypatch: pytest.MonkeyPatch) -> None:
    loops: list[asyncio.AbstractEventLoop] = []
    app = App()
    monkeypatch.setattr(_spikard, "app_run", lambda *_arguments: loops.append(app.loop))

    with pytest.raises(RuntimeError, match=r"it is not running$"):
        _ = app.loop
    app.run()
    app.run()

    with pytest.raises(RuntimeError, match=r"it is not running$"):
        _ = app.loop
    assert len(loops) == 2
    assert loops[0] is not loops[1]
    assert all(loop.is_closed() for loop in loops)


def test_the_number_of_sync_workers_must_be_positive() -> None:
    with pytest.raises(ValueError, match=r"^sync_workers must be at least 1, got 0$"):
        App(sync_workers=0)
