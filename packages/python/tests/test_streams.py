"""WebSocket and server-sent event routes against a real server."""

import asyncio
import contextlib
import json
import threading
from collections.abc import AsyncIterator
from concurrent.futures import ThreadPoolExecutor
from itertools import islice

import pytest
from spikard import App, SseContext, SseEvent, TestClient, WebSocket, WebSocketDisconnect
from spikard.streams import TestWebSocket

WAIT_SECONDS = 10


def ticker() -> App:
    app = App()

    @app.sse("/ticks/{name}")
    async def ticks(stream: SseContext) -> AsyncIterator[SseEvent]:
        start = int(stream.last_event_id or 0)
        for number in range(start + 1, start + 4):
            data = {"name": stream.path_params["name"], "number": number}
            yield SseEvent(data=data, event="tick", id=str(number), retry=500)

    return app


def test_an_event_stream_sends_type_id_data_and_retry() -> None:
    with TestClient.from_app(ticker()) as client, client.sse("/ticks/a") as events:
        first = list(islice(events, 3))

    assert [(event.event, event.id, event.retry) for event in first] == [
        ("tick", "1", 500),
        ("tick", "2", 500),
        ("tick", "3", 500),
    ]
    assert json.loads(first[0].data) == {"name": "a", "number": 1}


def test_clients_get_their_own_stream_and_resume_after_the_last_event_id() -> None:
    with TestClient.from_app(ticker()) as client, ThreadPoolExecutor() as pool:
        first = client.sse("/ticks/a")
        second = client.sse("/ticks/b", {"last-event-id": "7"})
        names = pool.submit(lambda: [json.loads(event.data)["name"] for event in islice(first, 3)])
        ids = pool.submit(lambda: [event.id for event in islice(second, 3)])

        assert names.result(WAIT_SECONDS) == ["a", "a", "a"]
        assert ids.result(WAIT_SECONDS) == ["8", "9", "10"]


def test_a_client_that_disconnects_stops_the_producer() -> None:
    cancelled = threading.Event()
    disconnected = threading.Event()
    app = App()

    @app.sse("/quiet", on_disconnect=lambda _stream: disconnected.set())
    async def quiet(_stream: SseContext) -> AsyncIterator[SseEvent]:
        try:
            yield SseEvent(data=1)
            await asyncio.Event().wait()
        finally:
            cancelled.set()

    with TestClient.from_app(app) as client:
        events = client.sse("/quiet")
        next(events)
        events.close()

        assert cancelled.wait(WAIT_SECONDS)
        assert disconnected.wait(WAIT_SECONDS)


def test_a_websocket_echoes_and_pushes_its_own_messages() -> None:
    app = App()

    @app.websocket("/echo")
    async def echo(socket: WebSocket) -> None:
        await socket.send_text("welcome")
        async for message in socket:
            await socket.send(message)

    with TestClient.from_app(app) as client, client.websocket("/echo") as socket:
        assert socket.receive_text() == "welcome"
        socket.send_text("hello")
        assert socket.receive_text() == "hello"
        socket.send_bytes(b"\x00\x01\xff")
        assert socket.receive_bytes() == b"\x00\x01\xff"


def test_the_handler_closes_with_its_own_code() -> None:
    app = App()

    @app.websocket("/bye")
    async def bye(socket: WebSocket) -> None:
        await socket.close(4001, "done")

    with TestClient.from_app(app) as client, client.websocket("/bye") as socket:
        with pytest.raises(WebSocketDisconnect):
            socket.receive()

        assert (socket.close_code, socket.close_reason) == (4001, "done")


def test_a_refused_close_code_is_not_remembered() -> None:
    class Refusing:
        def receive(self) -> None:
            raise RuntimeError("the connection is closed")

        def close(self, code: int, _reason: str) -> None:
            if code < 0:
                raise OverflowError("the code does not fit")

    socket = TestWebSocket(Refusing())
    with pytest.raises(OverflowError):
        socket.close(-1, "invalid")
    socket.close(4001, "enough")

    with pytest.raises(WebSocketDisconnect) as raised:
        socket.receive()

    assert (raised.value.code, raised.value.reason) == (4001, "enough")
    assert (socket.close_code, socket.close_reason) == (4001, "enough")


def test_a_connection_error_during_a_close_is_not_a_disconnect() -> None:
    class Failing:
        def receive(self) -> None:
            raise RuntimeError("the peer reset the connection")

        def close(self, _code: int, _reason: str) -> None:
            pass

    socket = TestWebSocket(Failing())
    socket.close()

    with pytest.raises(RuntimeError, match="reset"):
        socket.receive()


def test_the_handler_learns_the_close_code_of_the_client() -> None:
    closed = threading.Event()
    seen: list[tuple[int | None, str]] = []
    app = App()

    @app.websocket("/chat")
    async def chat(socket: WebSocket) -> None:
        async for _message in socket:
            pass
        seen.append((socket.close_code, socket.close_reason))
        closed.set()

    with TestClient.from_app(app) as client:
        client.websocket("/chat").close(4002, "leaving")

        assert closed.wait(WAIT_SECONDS)
    assert seen == [(4002, "leaving")]


def test_a_path_without_a_route_does_not_upgrade() -> None:
    with TestClient.from_app(App()) as client, pytest.raises(Exception, match="404"):
        client.websocket("/echo")


def test_a_startup_callback_of_a_test_server_can_use_the_loop() -> None:
    app = App()
    loops: list[asyncio.AbstractEventLoop] = []

    @app.on_startup
    def remember() -> None:
        loops.append(app.loop)

    with TestClient.from_app(app):
        assert loops == [app.loop]


def test_closing_an_old_client_again_keeps_the_new_server() -> None:
    app = App()
    first = TestClient.from_app(app)
    first.close()

    with TestClient.from_app(app):
        first.close()

        assert app.loop.is_running()


@pytest.mark.parametrize("waiting", [False, True])
def test_receive_after_the_client_closed_is_a_disconnect(waiting: bool) -> None:
    app = App()

    @app.websocket("/quiet")
    async def quiet(socket: WebSocket) -> None:
        async for _ in socket:
            pass

    with TestClient.from_app(app) as client, client.websocket("/quiet") as socket:
        closer = threading.Timer(0.2, socket.close, args=(4001, "enough"))
        if waiting:
            closer.start()
        else:
            socket.close(4001, "enough")
        with pytest.raises(WebSocketDisconnect) as raised:
            socket.receive()
        closer.cancel()

    assert (raised.value.code, raised.value.reason) == (4001, "enough")


def test_a_close_returns_when_the_native_runtime_is_gone() -> None:
    app = App()
    retained: list[WebSocket] = []
    disconnecting = threading.Event()
    server_stopped = threading.Event()
    closed = threading.Event()

    async def disconnected(_stream: SseContext) -> None:
        disconnecting.set()
        # Holds on, past a cancellation too, until the native runtime is shut down.
        while not server_stopped.is_set():
            with contextlib.suppress(asyncio.CancelledError):
                await asyncio.sleep(0.01)
        task = asyncio.current_task()
        assert task is not None
        # The end of the loop cancels this task, which also ends a wait that would never end by itself. So start the
        # close again after each such cancellation, until it ends by itself.
        while True:
            cancellations = task.cancelling()
            try:
                # Raises when the runtime is gone. The point is that it does not wait forever.
                await retained[0].close()
            except asyncio.CancelledError:
                if task.cancelling() != cancellations:
                    continue
            except RuntimeError:
                pass
            closed.set()
            return

    @app.websocket("/keep")
    async def keep(socket: WebSocket) -> None:
        retained.append(socket)
        await socket.send_text("kept")
        async for _ in socket:
            pass

    @app.sse("/events", on_disconnect=disconnected)
    async def events(_stream: SseContext) -> AsyncIterator[SseEvent]:
        yield SseEvent(1)
        await asyncio.Event().wait()

    client = TestClient.from_app(app)
    assert client.websocket("/keep").receive_text() == "kept"
    stream = client.sse("/events")
    next(stream)
    stream.close()
    assert disconnecting.wait(timeout=10)
    stop_loop = client._runtime.stop

    def stop_loop_after_the_server() -> None:
        server_stopped.set()
        stop_loop()

    client._runtime.stop = stop_loop_after_the_server
    stopping = threading.Thread(target=client.close, daemon=True)
    stopping.start()
    stopping.join(timeout=20)

    assert not stopping.is_alive()
    assert closed.is_set()


def test_the_client_sends_requests_and_gets_problem_responses() -> None:
    app = App()

    @app.get("/greeting")
    def greeting() -> dict[str, str]:
        return {"message": "hello"}

    with TestClient.from_app(app) as client:
        found = client.get("/greeting")
        missing = client.get("/missing")

    assert (found.status_code, found.json()) == (200, {"message": "hello"})
    assert missing.status_code == 404
    assert missing.headers["content-type"].startswith("application/problem+json")
