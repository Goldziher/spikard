"""Requests to a real server show how App derives schemas, binds parameters and maps results."""

import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path
from typing import Annotated, Any, NamedTuple, TypedDict

import msgspec
import pytest
from annotated_types import Ge, Predicate, Timezone

from spikard import App, Body, ProblemCode, Query
from spikard.schema import extract_json_schema

SERVER = Path(__file__).with_name("app_server.py")
STARTUP_ATTEMPTS = 60
STARTUP_DELAY_SECONDS = 0.25


class Reply(NamedTuple):
    """A response of the server."""

    status: int
    headers: dict[str, str]
    text: str

    @property
    def json(self) -> dict[str, object]:
        """The parsed body."""
        return json.loads(self.text)

    @property
    def error_locations(self) -> list[list[str]]:
        """Where the core found each validation error."""
        errors = json.loads(self.text)["errors"]
        return sorted(error["loc"] for error in errors)


class Client:
    """Sends requests to one server."""

    def __init__(self, port: int) -> None:
        self._base = f"http://127.0.0.1:{port}"

    def send(self, method: str, path: str, body: object = None, headers: dict[str, str] | None = None) -> Reply:
        """Send a request, with a JSON body unless it is ``None``."""
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(self._base + path, data=data, headers=headers or {}, method=method)
        if data is not None:
            request.add_header("content-type", "application/json")
        try:
            with urllib.request.urlopen(request, timeout=5) as response:
                return Reply(response.status, dict(response.headers), response.read().decode())
        except urllib.error.HTTPError as error:
            with error:
                return Reply(error.code, dict(error.headers), error.read().decode())


@pytest.fixture(scope="module")
def client() -> Iterator[Client]:
    """Start the application and wait until it accepts connections."""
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
        yield Client(port)
    finally:
        server.kill()
        server.wait()


def test_a_struct_body_reaches_an_async_handler_as_the_struct(client: Client) -> None:
    reply = client.send("POST", "/users", {"name": "Ada", "age": 36, "address": {"city": "London"}})
    assert reply.status == 200
    assert reply.json == {"name": "Ada", "age": 37, "address": {"city": "London"}}


def test_a_dataclass_body_reaches_a_sync_handler_with_its_defaults(client: Client) -> None:
    reply = client.send("POST", "/orders", {"sku": "a-1", "quantity": 2})
    assert reply.status == 200
    assert reply.json == {"type": "Order", "sku": "a-1", "quantity": 2, "note": "none"}


@pytest.mark.parametrize(
    ("path", "body", "locations"),
    [
        ("/users", {"name": "Ada"}, [["body", "age"]]),
        ("/users", {"name": "Ada", "age": "old"}, [["body", "age"]]),
        ("/orders", {"sku": "a-1"}, [["body", "quantity"]]),
        ("/orders", {"sku": "a-1", "quantity": "many"}, [["body", "quantity"]]),
        ("/orders", {"sku": 1, "quantity": 2}, [["body", "sku"]]),
    ],
)
def test_the_core_rejects_a_body_that_the_derived_schema_excludes(
    client: Client, path: str, body: dict[str, object], locations: list[list[str]]
) -> None:
    reply = client.send("POST", path, body)
    assert reply.status == 422
    assert reply.error_locations == locations


def test_the_code_of_a_422_response_is_the_exported_problem_code(client: Client) -> None:
    reply = client.send("POST", "/users", {"name": "Ada"})
    assert reply.status == ProblemCode.VALIDATION_ERROR.status
    assert reply.json["code"] == ProblemCode.VALIDATION_ERROR
    assert reply.json["type"] == ProblemCode.VALIDATION_ERROR.type_uri


def test_a_delete_route_receives_its_body(client: Client) -> None:
    reply = client.send("DELETE", "/orders", {"sku": "a-1", "quantity": 2})
    assert reply.status == 200
    assert reply.json == {"type": "Order", "sku": "a-1", "quantity": 2}


def test_a_delete_route_receives_its_body_beside_a_path_parameter(client: Client) -> None:
    reply = client.send("DELETE", "/users/ada", {"code": "left"})
    assert reply.status == 200
    assert reply.json == {"name": "ada", "reason": {"code": "left"}}


def test_the_core_rejects_a_delete_body_that_the_derived_schema_excludes(client: Client) -> None:
    reply = client.send("DELETE", "/orders", {"sku": "a-1"})
    assert reply.status == 422
    assert reply.error_locations == [["body", "quantity"]]


def test_route_takes_the_method_before_the_path(client: Client) -> None:
    reply = client.send("PATCH", "/orders/a-1", {})
    assert reply.status == 200
    assert reply.json == {"updated": "a-1"}


@pytest.mark.parametrize("method", ["GET", "HEAD", "OPTIONS", "TRACE", "CONNECT"])
def test_a_body_on_a_method_without_one_is_refused_at_registration(method: str) -> None:
    def by_type(flags: Flags) -> None:
        """Declares the body with a structured type."""

    def by_annotation(flags: Body[dict[str, int]]) -> None:
        """Declares the body with the generic marker."""

    def by_default(flags: object = Body()) -> None:  # noqa: B008
        """Declares the body with a marker as the default."""

    app = App()
    for handler in (by_type, by_annotation, by_default):
        with pytest.raises(ValueError, match=rf"^{method} /flags: parameter 'flags' declares a request body"):
            app.add_route(method, "/flags", handler)


def test_a_structured_query_parameter_is_not_a_body() -> None:
    def search(flags: Query[Flags]) -> None:
        """Marks the structured type as a query parameter."""

    App().add_route("GET", "/flags", search)


def test_an_unknown_method_is_refused_at_registration() -> None:
    with pytest.raises(ValueError, match=r"^Unsupported HTTP method: '/items'$"):
        App().route("/items", "GET")(print)


def test_path_and_query_values_arrive_with_their_types(client: Client) -> None:
    reply = client.send("GET", "/items/7?tags=a&tags=b&limit=3&verbose=true")
    assert reply.status == 200
    assert reply.json == {"item_id": 7, "tags": ["a", "b"], "limit": 3, "verbose": True}


def test_a_missing_query_value_takes_the_default_of_the_handler(client: Client) -> None:
    reply = client.send("GET", "/items/7?tags=a")
    assert reply.status == 200
    assert reply.json == {"item_id": 7, "tags": ["a"], "limit": 10, "verbose": False}


@pytest.mark.parametrize(
    ("path", "locations"),
    [
        ("/items/7", [["query", "tags"]]),
        ("/items/7?tags=a&limit=many", [["query", "limit"]]),
        ("/items/seven?tags=a", [["path", "item_id"]]),
    ],
)
def test_the_core_rejects_a_parameter_that_the_derived_schema_excludes(
    client: Client, path: str, locations: list[list[str]]
) -> None:
    reply = client.send("GET", path)
    assert reply.status == 422
    assert reply.error_locations == locations


@pytest.mark.parametrize("route", ["/declared-minimum", "/annotated-minimum", "/msgspec-minimum"])
def test_the_core_enforces_a_declared_constraint(client: Client, route: str) -> None:
    rejected = client.send("GET", f"{route}?value=0")
    assert rejected.status == 422
    assert rejected.error_locations == [["query", "value"]]
    accepted = client.send("GET", f"{route}?value=1")
    assert (accepted.status, accepted.json) == (200, {"value": 1})


@pytest.mark.parametrize(
    ("route", "value"),
    [
        ("/nullable-minimum", 1),
        ("/nullable-item-minimum", [1]),
        ("/merged-item-bounds", [1]),
    ],
)
def test_a_value_is_converted_before_a_nested_constraint_is_checked(client: Client, route: str, value: Any) -> None:
    assert client.send("GET", f"{route}?value=0").status == 422
    accepted = client.send("GET", f"{route}?value=1")
    assert (accepted.status, accepted.json) == (200, {"value": value})


def test_a_bound_of_the_annotation_and_one_of_its_metadata_both_apply_to_items(client: Client) -> None:
    assert client.send("GET", "/merged-item-bounds?value=10").status == 200
    assert client.send("GET", "/merged-item-bounds?value=11").status == 422


@pytest.mark.parametrize(
    "annotation",
    [
        Annotated[int, Predicate(bool)],
        Annotated[datetime, Timezone(...)],
        Annotated[str, Ge(1)],
        Annotated[int, msgspec.Meta(min_length=1)],
        Annotated[int, Query(schema={"minimum": 1})],
        list[Annotated[int, Predicate(bool)]],
        Annotated[bytes, msgspec.Meta(max_length=2)],
        Annotated[int, Ge(1)] | str | None,
        list[Annotated[int, Ge(1)]] | str | None,
        Annotated[int, msgspec.Meta(extra_json_schema={"minimum": 1})] | str | None,
        tuple[int, Annotated[int, Ge(1)]],
        tuple[Annotated[int, msgspec.Meta(ge=1)], int],
        Annotated[int, Ge(5), msgspec.Meta(ge=1)],
        Annotated[Annotated[int, Ge(5)] | None, msgspec.Meta(ge=1)],
        Annotated[int, Ge(5), msgspec.Meta(extra_json_schema={"minimum": 1})],
        Annotated[list[Annotated[int, Ge(5)]], msgspec.Meta(extra_json_schema={"items": {"minimum": 1}})],
        Annotated[int, msgspec.Meta(extra_json_schema={"maximum": 1}), msgspec.Meta(extra_json_schema={"maximum": 2})],
        dict[str, Annotated[int, Ge(1)]],
        Annotated[int, msgspec.Meta(ge=1, extra_json_schema={"type": "string"})],
    ],
)
def test_a_constraint_that_cannot_be_expressed_is_refused_at_registration(annotation: Any) -> None:
    def search(value: annotation) -> None:
        """Declares a constraint that the route cannot enforce."""

    search.__annotations__["value"] = annotation
    with pytest.raises(ValueError, match=r"^GET /search: parameter 'value': "):
        App().add_route("GET", "/search", search)


@pytest.mark.parametrize(
    ("annotation", "declared"),
    [
        (Annotated[Any, Ge(1)], {"type": "integer"}),
        (list[Annotated[Any, Ge(1)]], {"items": {"type": "integer"}}),
        (list[Annotated[str, msgspec.Meta(extra_json_schema={"type": ["string", "null"]})] | None], None),
        (Annotated[Any, msgspec.Meta(ge=1, extra_json_schema={"type": "integer"})], None),
        (list[Annotated[int, Ge(1)]] | None, None),
        (tuple[Annotated[int, Ge(1)], ...], None),
        (list[int], {"items": True}),
        (Annotated[Any, msgspec.Meta(extra_json_schema={"anyOf": [True, {"type": "integer"}]})], None),
    ],
)
def test_a_constraint_is_checked_against_the_declared_schema(annotation: Any, declared: dict[str, Any] | None) -> None:
    def search(value: Any = Query(schema=declared)) -> None:  # noqa: B008
        """Declares a schema that the marker completes."""

    search.__annotations__["value"] = annotation
    App().add_route("GET", "/search", search)


def test_a_declared_type_that_a_constraint_does_not_apply_to_is_refused() -> None:
    def search(value: Annotated[int, Ge(1)] = Query(schema={"type": "string"})) -> None:  # noqa: B008
        """Replaces the type of the annotation."""

    with pytest.raises(ValueError, match=r"^GET /search: parameter 'value': "):
        App().add_route("GET", "/search", search)


def test_headers_and_cookies_are_bound_by_name(client: Client) -> None:
    headers = {"X-Request-Source": "cli", "Cookie": "session=abc; theme=dark"}
    reply = client.send("GET", "/session?page=4", headers=headers)
    assert reply.status == 200
    assert reply.json == {"source": "cli", "session": "abc", "theme": "dark", "page": 4}


def test_marker_defaults_apply_to_absent_cookies_and_query_values(client: Client) -> None:
    reply = client.send("GET", "/session", headers={"X-Request-Source": "cli", "Cookie": "session=abc"})
    assert reply.status == 200
    assert reply.json == {"source": "cli", "session": "abc", "theme": "light", "page": 1}


def test_absent_required_headers_and_cookies_are_reported(client: Client) -> None:
    reply = client.send("GET", "/session")
    assert reply.status == 422
    assert reply.error_locations == [["cookie", "session"], ["headers", "x-request-source"]]


def test_a_response_object_sets_status_headers_and_body(client: Client) -> None:
    reply = client.send("GET", "/teapot")
    assert (reply.status, reply.headers["x-kind"], reply.text) == (418, "teapot", "short and stout")


@pytest.mark.parametrize("path", ["/raise-sync", "/raise-async"])
def test_an_exception_in_a_handler_is_a_fixed_problem_and_the_server_keeps_running(client: Client, path: str) -> None:
    reply = client.send("GET", path)
    assert (reply.status, reply.json["detail"]) == (500, "The server failed to process the request")
    assert "refused" not in reply.text
    assert client.send("GET", "/items/7?tags=a").status == 200


def test_an_http_error_is_the_problem_of_its_status(client: Client) -> None:
    reply = client.send("GET", "/http-error")
    assert reply.status == ProblemCode.NOT_FOUND.status
    assert reply.headers["content-type"].startswith("application/problem+json")
    assert reply.json == {
        "type": ProblemCode.NOT_FOUND.type_uri,
        "title": "Resource Not Found",
        "status": 404,
        "code": ProblemCode.NOT_FOUND,
        "detail": "no such item",
        "item_id": 7,
    }


def test_an_http_error_without_a_registered_status_is_about_blank(client: Client) -> None:
    reply = client.send("GET", "/http-error-async")
    assert (reply.status, reply.json["code"], reply.json["type"]) == (418, "about_blank", "about:blank")
    assert "detail" not in reply.json


class Point(NamedTuple):
    """A NamedTuple with one default."""

    x: int
    label: str = ""


class Movie(TypedDict):
    """A TypedDict."""

    title: str
    year: int


class Track(msgspec.Struct):
    """A msgspec struct."""

    title: str
    seconds: float


@dataclass
class Flags:
    """A dataclass with every primitive and a nested list."""

    name: str
    count: int
    ratio: float
    names: list[str]
    active: bool = True


@pytest.mark.parametrize(
    ("source", "types", "required"),
    [
        (Point, {"x": "integer", "label": "string"}, ["x"]),
        (Movie, {"title": "string", "year": "integer"}, ["title", "year"]),
        (Track, {"title": "string", "seconds": "number"}, ["title", "seconds"]),
        (
            Flags,
            {"name": "string", "count": "integer", "ratio": "number", "names": "array", "active": "boolean"},
            ["name", "count", "ratio", "names"],
        ),
    ],
)
def test_every_kind_of_host_type_gives_an_object_schema(
    source: type, types: dict[str, str], required: list[str]
) -> None:
    schema = extract_json_schema(source)
    assert schema is not None
    assert schema["type"] == "object"
    assert {name: field["type"] for name, field in schema["properties"].items()} == types
    assert sorted(schema["required"]) == sorted(required)
