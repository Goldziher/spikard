"""The server configuration set on App reaches the Rust core."""

import json
import socket
import subprocess
import sys
import time
import urllib.request
from http.client import HTTPMessage

import pytest

from spikard import (
    ApiKeyConfig,
    App,
    AsyncApiConfig,
    BackgroundTaskConfig,
    CompressionConfig,
    JwtAlgorithm,
    JwtConfig,
    JwtKeySource,
    RateLimitConfig,
    ServerConfig,
    StaticFilesConfig,
    _spikard,
)

STARTUP_ATTEMPTS = 60
STARTUP_DELAY_SECONDS = 0.25

SERVER = """
import sys
from spikard import App, ServerConfig

app = App(ServerConfig(port=int(sys.argv[1]), enable_request_id=True))


@app.get("/ping")
def ping() -> dict:
    return {"pong": True}


app.run()
"""


@pytest.fixture
def sent_configs(monkeypatch: pytest.MonkeyPatch) -> list[str | None]:
    """Record the configuration argument of each native run instead of starting a server."""
    sent: list[str | None] = []
    monkeypatch.setattr(_spikard, "app_run", lambda _registrations, config_json, _runtime: sent.append(config_json))
    return sent


def test_run_without_configuration_keeps_the_core_defaults(sent_configs: list[str | None]) -> None:
    App().run()
    assert sent_configs == [None]


def test_run_sends_set_fields_and_leaves_out_none(sent_configs: list[str | None]) -> None:
    config = ServerConfig(
        port=9001, max_body_size=None, response_headers_timeout_ms=None, compression=CompressionConfig(min_size=10)
    )
    App().config(config).run()

    assert len(sent_configs) == 1
    sent = json.loads(sent_configs[0] or "")
    assert sent["port"] == 9001
    assert sent["compression"] == {"gzip": True, "brotli": True, "min_size": 10, "quality": 6}
    for unset in ("max_body_size", "response_headers_timeout_ms", "jwt_auth", "background_tasks"):
        assert unset not in sent


def test_run_sends_nested_native_objects(sent_configs: list[str | None]) -> None:
    App(
        ServerConfig(
            jwt_auth=JwtConfig(key=JwtKeySource.secret("test-secret-key-do-not-use-in-production"), leeway_secs=5),
            static_files=[StaticFilesConfig(directory="public", route_prefix="/static", index_file=True)],
        )
    ).run()

    sent = json.loads(sent_configs[0] or "")
    assert sent["jwt_auth"] == {
        "algorithm": "HS256",
        "key": {"type": "secret", "secret": "test-secret-key-do-not-use-in-production"},
        "audience": [],
        "leeway_secs": 5,
    }
    assert sent["static_files"] == [
        {
            "directory": "public",
            "route_prefix": "/static",
            "index_file": True,
            "allow_well_known": False,
            "allow_external_symlinks": False,
        }
    ]


def test_run_sends_api_keys_given_as_strings(sent_configs: list[str | None]) -> None:
    config = ServerConfig(api_key_auth=ApiKeyConfig(keys=["test-key"]))
    assert "test-key" not in repr(config)
    App(config).run()

    sent = json.loads(sent_configs[0] or "")
    assert sent["api_key_auth"] == {"keys": ["test-key"]}


def test_a_route_takes_the_same_auth_settings_as_the_server() -> None:
    jwt_auth = JwtConfig(
        algorithm=JwtAlgorithm("HS512"), key=JwtKeySource.secret("test-secret-key-do-not-use-in-production")
    )
    api_key_auth = ApiKeyConfig(keys=["test-key"])
    app = App(ServerConfig(jwt_auth=jwt_auth, api_key_auth=api_key_auth))

    @app.get("/protected", middleware={"jwt_auth": jwt_auth, "api_key_auth": api_key_auth})
    def protected() -> dict:
        return {}

    app.into_router()


def test_run_sends_the_asyncapi_text_as_a_json_value(sent_configs: list[str | None]) -> None:
    App(ServerConfig(asyncapi=AsyncApiConfig(enabled=True, spec='{"asyncapi": "3.0.0", "info": null}'))).run()

    sent = json.loads(sent_configs[0] or "")
    assert sent["asyncapi"] == {
        "enabled": True,
        "spec": {"asyncapi": "3.0.0", "info": None},
        "enable_dev_endpoints": False,
    }


def test_asyncapi_text_that_is_not_json_names_the_field(sent_configs: list[str | None]) -> None:
    app = App(ServerConfig(asyncapi=AsyncApiConfig(enabled=True, spec="not json")))
    with pytest.raises(ValueError, match=r"^invalid server configuration: asyncapi\.spec: "):
        app.run()
    assert sent_configs == []


def test_a_value_the_core_rejects_names_the_field() -> None:
    app = App(ServerConfig(port=70_000))
    with pytest.raises(ValueError, match=r"^invalid server configuration: port: .*70000"):
        app.into_router()


def test_a_configuration_the_router_cannot_be_built_with_is_a_runtime_error() -> None:
    app = App(ServerConfig(rate_limit=RateLimitConfig(burst=0)))
    with pytest.raises(RuntimeError, match=r"^Failed to build server: rate_limit\.burst: must be at least 1"):
        app.into_router()


def test_into_router_does_not_support_background_tasks() -> None:
    app = App(ServerConfig(background_tasks=BackgroundTaskConfig(enabled=True)))
    with pytest.raises(RuntimeError, match=r"outside a Tokio runtime"):
        app.into_router()


def test_a_host_that_is_not_an_ip_address_is_a_runtime_error() -> None:
    app = App(ServerConfig(host="not an address"))
    with pytest.raises(RuntimeError, match=r"^Failed to build server: `not an address:\d+` is not a valid address"):
        app.run()


def _free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def _get_when_ready(server: subprocess.Popen[bytes], url: str) -> tuple[int, HTTPMessage]:
    for _ in range(STARTUP_ATTEMPTS):
        assert server.poll() is None, "the server exited before it accepted a connection"
        try:
            with urllib.request.urlopen(url, timeout=5) as response:
                return response.status, response.headers
        except OSError:
            time.sleep(STARTUP_DELAY_SECONDS)
    pytest.fail(f"no server at {url}")


def test_the_running_server_uses_the_configuration() -> None:
    port = _free_port()
    server = subprocess.Popen([sys.executable, "-c", SERVER, str(port)])
    try:
        status, headers = _get_when_ready(server, f"http://127.0.0.1:{port}/ping")
    finally:
        server.kill()
        server.wait()

    assert status == 200
    assert headers["x-request-id"]
