# region: test
import http.client
import importlib.util
import json
import os
import socket
import subprocess
import sys
import time

import pytest
from spikard import TestClient


def load_app(path):
    spec = importlib.util.spec_from_file_location("testing_app", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


async def test_the_handler_adds_the_numbers(app_path):
    # A route decorator returns the handler unchanged, so a test can await it without a server.
    module = load_app(app_path)

    assert await module.add(module.Numbers(numbers=[1, 2, 3])) == {"sum": 6}


@pytest.fixture
def port(app_path):
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        free_port = probe.getsockname()[1]
    process = subprocess.Popen([sys.executable, app_path], env={**os.environ, "PORT": str(free_port)})
    try:
        for _ in range(300):
            assert process.poll() is None, "the app exited before it was ready"
            try:
                socket.create_connection(("127.0.0.1", free_port), timeout=1).close()
                break
            except OSError:
                time.sleep(0.1)
        else:
            pytest.fail("the app did not start in time")
        yield free_port
    finally:
        process.terminate()
        process.wait(timeout=10)


def test_the_route_adds_the_numbers(port):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    connection.request("POST", "/sum", json.dumps({"numbers": [4, 5]}), {"content-type": "application/json"})
    response = connection.getresponse()

    assert response.status == 200
    assert json.loads(response.read()) == {"sum": 9}
    connection.close()


# endregion


def test_the_client_sends_a_request(app_path):
    app = load_app(app_path).app

    # region: client
    with TestClient.from_app(app) as client:
        response = client.post("/sum", json={"numbers": [4, 5]})

        assert response.status_code == 200
        assert response.json() == {"sum": 9}
    # endregion
