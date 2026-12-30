"""A project that `spikard generate openapi` writes refuses requests without credentials.

The project is the snapshot for `testing_data/openapi_schemas/security_3_1.yaml`.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from collections.abc import Iterator

PROJECTS = Path(__file__).parents[3] / "crates/spikard-codegen/tests/fixtures/security_projects"
FILES = ("__init__", "models", "routes", "handlers")
STARTUP_ATTEMPTS = 60
STARTUP_DELAY_SECONDS = 0.25
SECRET = "a-test-secret-of-at-least-32-bytes"
KEY = {"X-Reports-Key": "report-key"}

SERVER = """
import sys

from api import handlers, models
from api.routes import create_app
from spikard import ServerConfig


async def answer(self, *args, **kwargs) -> models.Reply:
    return models.Reply(ok=True)


async def authorize_oidc(self, credential, scopes) -> int:
    return 200 if credential and scopes == ["profile"] else 401


async def authorize_partner_key(self, credential, scopes) -> int:
    if credential is None:
        return 401
    return 200 if credential == "good" else 403


async def authorize_client_certificate(self, credential, scopes) -> int:
    return 500


operations = [name for name in vars(handlers.ApiHandlers) if name[0] != "_" and not name.startswith("authorize_")]
Answers = type(
    "Answers",
    (handlers.ApiHandlers,),
    dict.fromkeys(operations, answer)
    | {
        "authorize_oidc": authorize_oidc,
        "authorize_partner_key": authorize_partner_key,
        "authorize_client_certificate": authorize_client_certificate,
    },
)
app = create_app(Answers(), handlers.security)
app.config(ServerConfig(port=int(sys.argv[1]))).run()
"""


def _token(*roles: str) -> dict[str, str]:
    def encode(part: bytes) -> str:
        return base64.urlsafe_b64encode(part).rstrip(b"=").decode()

    claims = {"sub": "tester", "exp": int(time.time()) + 600, "roles": roles}
    signed = ".".join(encode(json.dumps(part).encode()) for part in ({"alg": "HS256", "typ": "JWT"}, claims))
    signature = hmac.new(SECRET.encode(), signed.encode(), hashlib.sha256).digest()
    return {"Authorization": f"Bearer {signed}.{encode(signature)}"}


def _free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def _status(url: str, headers: dict[str, str], body: object = None) -> int:
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, headers=headers, method="GET" if body is None else "PUT")
    if data is not None:
        request.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status
    except urllib.error.HTTPError as error:
        with error:
            return error.code


def _write_project(directory: Path, models: str) -> None:
    api = directory / "api"
    api.mkdir()
    for name in FILES:
        code = (PROJECTS / f"python_{models}.{name}.py.txt").read_text(encoding="utf-8")
        (api / f"{name}.py").write_text(code, encoding="utf-8")


@pytest.fixture(scope="module", params=["msgspec", "dataclass"])
def url(request: pytest.FixtureRequest, tmp_path_factory: pytest.TempPathFactory) -> Iterator[str]:
    project = tmp_path_factory.mktemp("project")
    _write_project(project, request.param)
    (project / "server.py").write_text(SERVER, encoding="utf-8")
    port = _free_port()
    env = os.environ | {
        "BEARER_AUTH_JWT_SECRET": SECRET,
        "API_KEY_KEYS": "report-key,second-key",
    }
    server = subprocess.Popen([sys.executable, "server.py", str(port)], cwd=project, env=env)
    try:
        address = f"http://127.0.0.1:{port}"
        for _ in range(STARTUP_ATTEMPTS):
            assert server.poll() is None, "the server exited before it accepted a connection"
            try:
                _status(f"{address}/health", {})
                break
            except OSError:
                time.sleep(STARTUP_DELAY_SECONDS)
        else:
            pytest.fail(f"no server at {address}")
        yield address
    finally:
        server.kill()
        server.wait()


@pytest.mark.parametrize(
    ("path", "headers", "status"),
    [
        ("/health", {}, 200),
        ("/feed", {}, 200),
        ("/me", {}, 401),
        ("/me", {"Authorization": "Bearer a.b.c"}, 401),
        ("/me", KEY, 401),
        ("/me", _token(), 200),
        ("/admin", _token(), 403),
        ("/admin", _token("admin"), 200),
        ("/reports", {}, 401),
        ("/reports", {"X-Reports-Key": "another"}, 401),
        ("/reports", KEY, 200),
        ("/either", {}, 401),
        ("/either", KEY, 200),
        ("/oidc?partner_key=good", {}, 401),
        ("/oidc", _token(), 401),
        ("/oidc?partner_key=bad", _token(), 403),
        ("/oidc?partner_key=good", _token(), 200),
        ("/mtls", {}, 401),
        ("/basic", _token(), 401),
    ],
)
def test_an_operation_needs_its_credentials(url: str, path: str, headers: dict[str, str], status: int) -> None:
    assert _status(url + path, headers) == status


@pytest.mark.parametrize(("headers", "status"), [(_token(), 401), (KEY, 401), (_token() | KEY, 201)])
def test_two_schemes_are_needed_together(url: str, headers: dict[str, str], status: int) -> None:
    # The handler returns a model, and the specification documents 201 for it.
    assert _status(f"{url}/reports/7", headers, {"ok": True}) == status


def test_the_application_does_not_start_without_a_secret(tmp_path: Path) -> None:
    _write_project(tmp_path, "msgspec")
    env = {name: value for name, value in os.environ.items() if name != "BEARER_AUTH_JWT_SECRET"}
    result = subprocess.run(
        [sys.executable, "-c", "import api.handlers"],
        cwd=tmp_path,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode != 0
    assert "set the environment variable BEARER_AUTH_JWT_SECRET" in result.stderr
