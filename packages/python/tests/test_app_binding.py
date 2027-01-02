"""The App of a test client in this process derives schemas, binds each source of a request and maps results."""

import asyncio
import json
import logging
import threading
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from datetime import date
from typing import Any, NamedTuple, NoReturn, TypedDict

import msgspec
import pytest

from spikard import App, Body, Cookie, Header, NotFoundError, Path, Query, TestClient


class Reply(NamedTuple):
    """A response of the server."""

    status: int
    text: str

    @property
    def json(self) -> Any:
        """The parsed body."""
        return json.loads(self.text)

    @property
    def errors(self) -> list[tuple[list[str], str]]:
        """The location and type of each validation error."""
        return sorted((error["loc"], error["type"]) for error in self.json["errors"])


def send(
    client: TestClient, method: str, path: str, body: object = None, headers: dict[str, str] | None = None
) -> Reply:
    """Send a request to the server of ``client``, with a JSON body unless it is ``None``."""
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(client.base_url + path, data=data, headers=headers or {}, method=method)
    if data is not None:
        request.add_header("content-type", "application/json")
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return Reply(response.status, response.read().decode())
    except urllib.error.HTTPError as error:
        with error:
            return Reply(error.code, error.read().decode())


@dataclass
class Dimensions:
    """A dataclass inside another one."""

    width: int
    height: int


@dataclass
class Parcel:
    """A dataclass body with a nested object, a list and a default."""

    size: Dimensions
    labels: list[str]
    fragile: bool = False


class Movie(TypedDict):
    """A TypedDict body."""

    title: str
    year: int


class Track(msgspec.Struct):
    """A msgspec body and response."""

    title: str
    seconds: float


def build_app() -> App:
    """Declare one route for each behaviour."""
    app = App()

    @app.post("/parcels")
    def create_parcel(parcel: Parcel) -> dict[str, Any]:
        return {"type": type(parcel).__name__, "labels": parcel.labels, "fragile": parcel.fragile}

    @app.put("/movies")
    def replace_movie(movie: Movie) -> Movie:
        return movie

    @app.post("/tracks")
    async def create_track(track: Body[Track]) -> Track:
        return Track(title=f"{type(track).__name__}:{track.title}", seconds=track.seconds * 2)

    @app.get("/users/{user}/days/{day}")
    def read_day(user: str, day: date) -> dict[str, Any]:
        return {"user": user, "type": type(day).__name__, "day": day.isoformat()}

    @app.get("/marked/{number}")
    def read_marked(number: Path[int] = Path()) -> dict[str, Any]:  # noqa: B008
        return {"number": number}

    @app.get("/scalars")
    def read_scalars(
        price: float,
        flag: bool,
        ids: Query[list[int]] = Query(default_factory=list),  # noqa: B008
    ) -> dict[str, Any]:
        return {"price": price, "flag": flag, "ids": ids}

    @app.get("/headers")
    def read_headers(
        x_retry_count: int = Header(),
        x_trace: str | None = Header(default=None),
        x_mode: str = Header(default_factory=lambda: "safe"),
    ) -> dict[str, Any]:
        return {"retry": x_retry_count, "trace": x_trace, "mode": x_mode}

    @app.get("/cookies")
    def read_cookies(visits: int = Cookie(), theme: str | None = Cookie(default=None)) -> dict[str, Any]:
        return {"visits": visits, "theme": theme}

    @app.get("/thread/async")
    async def async_thread() -> dict[str, Any]:
        await asyncio.sleep(0)
        return {"on_app_loop": asyncio.get_running_loop() is app.loop}

    @app.get("/thread/sync")
    def sync_thread() -> dict[str, Any]:
        loop_thread = asyncio.run_coroutine_threadsafe(current_thread(), app.loop).result(timeout=5)
        return {"on_loop_thread": threading.get_ident() == loop_thread}

    @app.get("/nothing")
    def nothing() -> None:
        return None

    @app.get("/missing-record")
    def missing_record() -> NoReturn:
        raise NotFoundError("secret record 17")

    @app.get("/broken-lookup")
    async def broken_lookup() -> NoReturn:
        raise KeyError("secret-key")

    @app.get("/unserialisable")
    def unserialisable() -> object:
        return object()

    return app


async def current_thread() -> int:
    """Return the identifier of the thread that runs the event loop."""
    return threading.get_ident()


@pytest.fixture(scope="module")
def client() -> Iterator[TestClient]:
    """Serve the application from this process."""
    with TestClient.from_app(build_app()) as test_client:
        yield test_client


@pytest.mark.parametrize(
    ("method", "path", "body", "expected"),
    [
        (
            "POST",
            "/parcels",
            {"size": {"width": 1, "height": 2}, "labels": ["a"]},
            {"type": "Parcel", "labels": ["a"], "fragile": False},
        ),
        ("PUT", "/movies", {"title": "Heat", "year": 1995}, {"title": "Heat", "year": 1995}),
        ("POST", "/tracks", {"title": "Intro", "seconds": 1.5}, {"title": "Track:Intro", "seconds": 3.0}),
    ],
)
def test_a_body_arrives_as_the_declared_type(
    client: TestClient, method: str, path: str, body: dict[str, Any], expected: dict[str, Any]
) -> None:
    reply = send(client, method, path, body)
    assert (reply.status, reply.json) == (200, expected)


@pytest.mark.parametrize(
    ("method", "path", "body", "errors"),
    [
        (
            "POST",
            "/parcels",
            {"size": {"width": "wide", "height": 2}, "labels": []},
            [(["body", "size", "width"], "int_parsing")],
        ),
        ("POST", "/parcels", {"size": {"width": 1, "height": 2}}, [(["body", "labels"], "missing")]),
        (
            "POST",
            "/parcels",
            {"size": {"width": 1, "height": 2}, "labels": [3]},
            [(["body", "labels", "0"], "type_error")],
        ),
        ("PUT", "/movies", {"title": "Heat"}, [(["body", "year"], "missing")]),
        ("POST", "/tracks", {"title": 7, "seconds": 1}, [(["body", "title"], "string_type")]),
    ],
)
def test_the_schema_of_a_host_type_rejects_a_body(
    client: TestClient, method: str, path: str, body: dict[str, Any], errors: list[tuple[list[str], str]]
) -> None:
    reply = send(client, method, path, body)
    assert reply.status == 422
    assert reply.errors == errors


def test_path_segments_are_converted_to_the_annotated_types(client: TestClient) -> None:
    reply = send(client, "GET", "/users/42/days/2024-02-29")
    assert (reply.status, reply.json) == (200, {"user": "42", "type": "date", "day": "2024-02-29"})
    marked = send(client, "GET", "/marked/8")
    assert (marked.status, marked.json) == (200, {"number": 8})


@pytest.mark.parametrize(
    ("path", "location", "error"),
    [
        ("/users/42/days/2023-02-29", ["path", "day"], "date_parsing"),
        ("/marked/eight", ["path", "number"], "int_parsing"),
    ],
)
def test_a_path_segment_of_the_wrong_type_is_rejected(
    client: TestClient, path: str, location: list[str], error: str
) -> None:
    reply = send(client, "GET", path)
    assert reply.status == 422
    assert reply.errors == [(location, error)]


@pytest.mark.parametrize(
    ("query", "expected"),
    [
        ("price=2.5&flag=false&ids=3&ids=4", {"price": 2.5, "flag": False, "ids": [3, 4]}),
        ("price=2&flag=true", {"price": 2.0, "flag": True, "ids": []}),
    ],
)
def test_query_values_are_converted_to_the_annotated_types(
    client: TestClient, query: str, expected: dict[str, Any]
) -> None:
    reply = send(client, "GET", f"/scalars?{query}")
    assert (reply.status, reply.json) == (200, expected)


def test_query_values_of_the_wrong_type_are_rejected(client: TestClient) -> None:
    reply = send(client, "GET", "/scalars?price=free&flag=perhaps&ids=x")
    assert reply.status == 422
    assert reply.errors == [
        (["query", "flag"], "bool_parsing"),
        (["query", "ids"], "int_parsing"),
        (["query", "price"], "float_parsing"),
    ]


@pytest.mark.parametrize(
    ("headers", "expected"),
    [
        ({"X-Retry-Count": "3"}, {"retry": 3, "trace": None, "mode": "safe"}),
        ({"x-retry-count": "0", "X-Trace": "abc", "X-Mode": "fast"}, {"retry": 0, "trace": "abc", "mode": "fast"}),
    ],
)
def test_headers_are_bound_with_their_types_and_defaults(
    client: TestClient, headers: dict[str, str], expected: dict[str, Any]
) -> None:
    reply = send(client, "GET", "/headers", headers=headers)
    assert (reply.status, reply.json) == (200, expected)


@pytest.mark.parametrize(
    ("cookie", "expected"),
    [
        ("visits=5", {"visits": 5, "theme": None}),
        ("theme=dark; visits=6", {"visits": 6, "theme": "dark"}),
    ],
)
def test_cookies_are_bound_with_their_types_and_defaults(
    client: TestClient, cookie: str, expected: dict[str, Any]
) -> None:
    reply = send(client, "GET", "/cookies", headers={"Cookie": cookie})
    assert (reply.status, reply.json) == (200, expected)


@pytest.mark.parametrize(
    ("path", "headers", "location"),
    [
        ("/headers", {"X-Retry-Count": "often"}, ["headers", "x-retry-count"]),
        ("/cookies", {"Cookie": "visits=many"}, ["cookie", "visits"]),
    ],
)
def test_a_header_or_cookie_of_the_wrong_type_is_rejected(
    client: TestClient, path: str, headers: dict[str, str], location: list[str]
) -> None:
    reply = send(client, "GET", path, headers=headers)
    assert reply.status == 422
    assert reply.errors == [(location, "int_parsing")]


def test_an_async_handler_runs_on_the_loop_of_the_application(client: TestClient) -> None:
    reply = send(client, "GET", "/thread/async")
    assert (reply.status, reply.json) == (200, {"on_app_loop": True})


def test_a_sync_handler_runs_on_another_thread_than_the_loop(client: TestClient) -> None:
    reply = send(client, "GET", "/thread/sync")
    assert (reply.status, reply.json) == (200, {"on_loop_thread": False})


def test_a_handler_that_returns_none_gives_an_empty_response(client: TestClient) -> None:
    assert send(client, "GET", "/nothing") == Reply(200, "")


@pytest.mark.parametrize(
    ("path", "exception"),
    [("/missing-record", NotFoundError), ("/broken-lookup", KeyError)],
)
def test_an_exception_is_logged_and_hidden_from_the_client(
    client: TestClient, caplog: pytest.LogCaptureFixture, path: str, exception: type[Exception]
) -> None:
    with caplog.at_level(logging.ERROR, logger="spikard.app"):
        reply = send(client, "GET", path)
    assert reply.status == 500
    assert reply.json["code"] == "internal_server_error"
    assert "secret" not in reply.text
    logged = [record.exc_info[0] for record in caplog.records if record.name == "spikard.app" and record.exc_info]
    assert logged == [exception]


def test_a_result_that_is_not_json_is_a_server_error(client: TestClient) -> None:
    reply = send(client, "GET", "/unserialisable")
    assert reply.status == 500
    assert reply.json["code"] == "internal_server_error"
