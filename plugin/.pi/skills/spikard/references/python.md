<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:9ffa58acdb53851439a419305caeef5e045e26e3c79705557633d1d21c4928e8
Source-Hash: blake3:051cb61099efe6e16e7a123b380aab28f8a49c84df257aaa0e1b27ba96cbb1ec
Schema-Version: v1
-->

# Python

```bash
pip install spikard
```

Run a program with `python app.py`. It listens on `http://127.0.0.1:8000`.

## Handler

<!-- example: python/hello-world/app -->

```python
import os

from spikard import App, ServerConfig

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


@app.get("/hello/{name}")
async def hello(name: str) -> dict[str, str]:
    """Greet the name in the path."""
    return {"message": f"Hello, {name}!"}


if __name__ == "__main__":
    app.run()
```

- `app.get`, `app.post`, `app.put`, `app.patch`, `app.delete`, `app.head` and `app.options` take the path. A handler is a function or a coroutine.
- A parameter with the name of a path segment gets that segment, converted to its annotation. Any other parameter is a query parameter, and is required unless it has a default.
- The return value is the body of a 200 response. Return `Response(content=..., status_code=..., headers=...)` for another status.

## Validation

<!-- example: python/validation/app -->

```python
import os
from typing import Annotated

from msgspec import Meta, Struct
from spikard import App, Body, ServerConfig

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


class Order(Struct):
    """The body of a new order."""

    item: Annotated[str, Meta(min_length=2)]
    quantity: Annotated[int, Meta(ge=1, le=100)]


@app.post("/orders")
async def create_order(order: Body[Order]) -> Order:
    """Return the order. An invalid body gets a 422 response and never reaches this handler."""
    return order


if __name__ == "__main__":
    app.run()
```

`Body[...]` marks the request body. A `msgspec.Struct` carries limits in `Meta`. A dataclass and a `TypedDict` also work, without limits.

## Authentication

<!-- example: python/auth/app -->

```python
import os
import sys

from spikard import ApiKeyConfig, App, AuthorizationConfig, JwtConfig, JwtKeySource, ServerConfig


def required_env(name: str) -> str:
    """Return an environment variable, or stop when it is not set."""
    value = os.environ.get(name)
    if not value:
        sys.exit(f"set the {name} environment variable")
    return value


# The secret needs at least 32 bytes.
jwt = JwtConfig(key=JwtKeySource.secret(required_env("JWT_SECRET")))
api_key = ApiKeyConfig(keys=[required_env("API_KEY")], header_name="x-api-key")
admins = AuthorizationConfig(required_roles=["admin"])

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


@app.get("/account", middleware={"jwt_auth": jwt})
async def account() -> dict[str, str]:
    """Answer any caller with a valid token."""
    return {"plan": "free"}


@app.get("/admin", middleware={"jwt_auth": jwt, "authorization": admins})
async def admin() -> dict[str, int]:
    """Answer a caller whose token has the admin role."""
    return {"users": 3}


@app.get("/report", middleware={"api_key_auth": api_key})
async def report() -> dict[str, int]:
    """Answer a caller with a valid API key."""
    return {"orders": 12}


if __name__ == "__main__":
    app.run()
```

`middleware` also takes `cors`, `compression`, `body_limit`, `request_timeout`, `rate_limit` and `request_id`. An unknown key is an error.

## Configuration

Pass `ServerConfig` from `spikard` to the constructor, for example `App(ServerConfig(host="0.0.0.0", port=8080))`. `max_body_size` and `response_headers_timeout_ms` are options of the same class.

## Errors

<!-- example: python/error-handling/app -->

```python
import json
import os

from spikard import App, Response, ServerConfig

ORDERS = {"1": "open", "2": "shipped"}

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


def problem(status: int, type_uri: str, title: str, detail: str) -> Response:
    """Build a problem details response."""
    return Response(
        content=json.dumps({"type": type_uri, "title": title, "status": status, "detail": detail}),
        status_code=status,
        headers={"content-type": "application/problem+json"},
    )


def not_found() -> Response:
    """Build the response for an order that does not exist."""
    return problem(404, "https://example.com/problems/no-order", "Order Not Found", "There is no such order")


@app.get("/orders/{order_id}")
async def get_order(order_id: str) -> object:
    """Return the status of an order."""
    status = ORDERS.get(order_id)
    if status is None:
        return not_found()
    return {"status": status}


@app.delete("/orders/{order_id}")
async def cancel_order(order_id: str) -> object:
    """Cancel an order, unless it has been shipped."""
    status = ORDERS.get(order_id)
    if status is None:
        return not_found()
    if status == "shipped":
        return problem(
            409,
            "https://example.com/problems/order-shipped",
            "Order Already Shipped",
            "A shipped order cannot be cancelled",
        )
    return {"status": "cancelled"}


if __name__ == "__main__":
    app.run()
```

## Tests

The application under test:

<!-- example: python/testing/app -->

```python
import os

from msgspec import Struct
from spikard import App, Body, ServerConfig

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


class Numbers(Struct):
    """The numbers to add."""

    numbers: list[int]


@app.post("/sum")
async def add(payload: Body[Numbers]) -> dict[str, int]:
    """Return the sum of the numbers."""
    return {"sum": sum(payload.numbers)}


if __name__ == "__main__":
    app.run()
```

A route decorator returns the function unchanged, so a test can call it. The package exports a `TestClient`, but it cannot be created for an application and has no method for HTTP routes. To test a route, start the program on a free port.

<!-- example: python/testing/test -->

```python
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
```

`app_path` is a fixture of your project that returns the path of `app.py`. The coroutine test needs a pytest plugin for `asyncio`.
