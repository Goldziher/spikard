import os
import secrets
import subprocess
import sys
import time

import jwt
import pytest


@pytest.fixture
def jwt_secret():
    return secrets.token_hex(32)


@pytest.fixture
def api_key():
    return secrets.token_hex(32)


@pytest.fixture
def server(start, jwt_secret, api_key):
    return start(JWT_SECRET=jwt_secret, API_KEY=api_key)


def bearer(secret, *roles):
    claims = {"sub": "ada", "exp": int(time.time()) + 60, "roles": list(roles)}
    return {"authorization": f"Bearer {jwt.encode(claims, secret, algorithm='HS256')}"}


def test_a_valid_token_reaches_the_handler(server, jwt_secret):
    reply = server.request("GET", "/account", headers=bearer(jwt_secret))

    assert reply.status == 200
    assert reply.json() == {"plan": "free"}


def test_a_missing_or_forged_token_is_unauthorized(server):
    missing = server.request("GET", "/account")
    assert missing.status == 401
    assert missing.json()["title"] == "Missing or invalid Authorization header"

    forged = server.request("GET", "/account", headers=bearer(secrets.token_hex(32), "admin"))
    assert forged.status == 401
    assert forged.json()["title"] == "JWT validation failed"


def test_the_admin_route_needs_the_admin_role(server, jwt_secret):
    denied = server.request("GET", "/admin", headers=bearer(jwt_secret, "member"))
    assert denied.status == 403
    assert denied.json()["title"] == "Insufficient permissions"

    allowed = server.request("GET", "/admin", headers=bearer(jwt_secret, "admin"))
    assert allowed.status == 200
    assert allowed.json() == {"users": 3}


def test_the_report_route_needs_the_api_key(server, api_key):
    missing = server.request("GET", "/report")
    assert missing.status == 401
    assert missing.json()["title"] == "Missing API key"

    wrong = server.request("GET", "/report", headers={"x-api-key": "wrong"})
    assert wrong.status == 401
    assert wrong.json()["title"] == "Invalid API key"

    reply = server.request("GET", "/report", headers={"x-api-key": api_key})
    assert reply.status == 200
    assert reply.json() == {"orders": 12}


def test_the_app_does_not_start_without_a_secret(app_path):
    env = {name: value for name, value in os.environ.items() if name not in {"JWT_SECRET", "API_KEY"}}
    result = subprocess.run(
        [sys.executable, app_path], env=env, capture_output=True, text=True, timeout=60, check=False
    )

    assert result.returncode == 1
    assert "JWT_SECRET" in result.stderr
