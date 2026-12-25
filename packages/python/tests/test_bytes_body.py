"""A handler that declares its body as bytes receives it as it was sent."""

import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

import pytest

from .test_server_config import STARTUP_ATTEMPTS, STARTUP_DELAY_SECONDS, _free_port

SERVER = """
import sys
from spikard import App, Body, ServerConfig

app = App(ServerConfig(port=int(sys.argv[1])))


@app.post("/upload")
def upload(body: bytes = Body()) -> dict:
    return {"type": type(body).__name__, "size": len(body), "hex": body.hex()}


app.run()
"""


def _post_when_ready(server: subprocess.Popen[bytes], request: urllib.request.Request) -> dict[str, object]:
    for _ in range(STARTUP_ATTEMPTS):
        assert server.poll() is None, "the server exited before it accepted a connection"
        try:
            with urllib.request.urlopen(request, timeout=5) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            pytest.fail(f"status {error.code}: {error.read()!r}")
        except OSError:
            time.sleep(STARTUP_DELAY_SECONDS)
    pytest.fail(f"no server at {request.full_url}")


@pytest.mark.parametrize("payload", [b"\x00\xff{not json\r\n", b'{"a": 1}', b""], ids=["binary", "json-text", "empty"])
def test_a_bytes_body_is_not_parsed(payload: bytes) -> None:
    port = _free_port()
    env = {name: value for name, value in os.environ.items() if name != "SPIKARD_SERVER_PORT"}
    server = subprocess.Popen([sys.executable, "-c", SERVER, str(port)], env=env)
    try:
        request = urllib.request.Request(
            f"http://127.0.0.1:{port}/upload",
            data=payload,
            headers={"content-type": "application/octet-stream"},
            method="POST",
        )
        answer = _post_when_ready(server, request)
    finally:
        server.kill()
        server.wait()

    assert answer == {"type": "bytes", "size": len(payload), "hex": payload.hex()}
