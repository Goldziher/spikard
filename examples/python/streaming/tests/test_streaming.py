# region: test
import importlib.util
import json

from spikard import TestClient


def load_app(path):
    spec = importlib.util.spec_from_file_location("streaming_app", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.app


def test_the_websocket_echoes(app_path):
    with TestClient.from_app(load_app(app_path)) as client, client.websocket("/echo") as socket:
        socket.send_text("hello")

        assert socket.receive_text() == "hello"


def test_the_stream_counts_on(app_path):
    with TestClient.from_app(load_app(app_path)) as client, client.sse("/count", {"last-event-id": "4"}) as events:
        event = next(events)

        assert event.id == "5"
        assert json.loads(event.data) == {"number": 5}


# endregion
