"""The application that test_app.py starts and sends requests to."""

import dataclasses
import sys
from typing import Annotated, Any, NoReturn

import msgspec
from annotated_types import Ge

from spikard import App, Body, Cookie, HTTPError, Header, Query, Response, ServerConfig


class Address(msgspec.Struct):
    """A struct inside a request body."""

    city: str


class User(msgspec.Struct):
    """A body marked with ``Body``."""

    name: str
    age: int
    address: Address | None = None


@dataclasses.dataclass
class Order:
    """A body recognised by its type."""

    sku: str
    quantity: int
    note: str = "none"


app = App(ServerConfig(port=int(sys.argv[1])))


@app.post("/users")
async def create_user(user: Body[User]) -> User:
    if not isinstance(user, User):
        raise TypeError(type(user).__name__)
    user.age += 1
    return user


@app.post("/orders")
def create_order(order: Order) -> dict[str, Any]:
    return {"type": type(order).__name__, "sku": order.sku, "quantity": order.quantity, "note": order.note}


@app.delete("/orders")
def delete_order(order: Order) -> dict[str, Any]:
    return {"type": type(order).__name__, "sku": order.sku, "quantity": order.quantity}


@app.delete("/users/{name}")
async def delete_user(name: str, reason: Body[dict[str, Any]]) -> dict[str, Any]:
    return {"name": name, "reason": reason}


@app.route("PATCH", "/orders/{sku}")
def update_order(sku: str) -> dict[str, Any]:
    return {"updated": sku}


@app.get("/items/{item_id:int}")
def read_item(item_id: int, tags: list[str], limit: int = 10, *, verbose: bool = False) -> dict[str, Any]:
    return {"item_id": item_id, "tags": tags, "limit": limit, "verbose": verbose}


@app.get("/session")
async def read_session(
    x_request_source: str = Header(),
    session: str = Cookie(),
    theme: str = Cookie(default="light"),
    page: Query[int] = Query(default=1),  # noqa: B008
) -> dict[str, Any]:
    return {"source": x_request_source, "session": session, "theme": theme, "page": page}


@app.get("/declared-minimum")
def declared_minimum(value: int = Query(schema={"type": "integer", "minimum": 1})) -> dict[str, Any]:  # noqa: B008
    return {"value": value}


@app.get("/annotated-minimum")
def annotated_minimum(value: Annotated[int, Ge(1)]) -> dict[str, Any]:
    return {"value": value}


@app.get("/msgspec-minimum")
def msgspec_minimum(value: Annotated[int, msgspec.Meta(ge=1)]) -> dict[str, Any]:
    return {"value": value}


@app.get("/nullable-minimum")
def nullable_minimum(value: int = Query(schema={"type": ["integer", "null"], "minimum": 1})) -> dict[str, Any]:  # noqa: B008
    return {"value": value}


@app.get("/nullable-item-minimum")
def nullable_item_minimum(
    value: list[Annotated[int, msgspec.Meta(ge=1, extra_json_schema={"type": ["integer", "null"]})]],
) -> dict[str, Any]:
    return {"value": value}


@app.get("/merged-item-bounds")
def merged_item_bounds(
    value: Annotated[list[Annotated[int, Ge(1)]], msgspec.Meta(extra_json_schema={"items": {"maximum": 10}})],
) -> dict[str, Any]:
    return {"value": value}


@app.get("/teapot")
def teapot() -> Response:
    return Response(status_code=418, headers={"x-kind": "teapot"}, content="short and stout")


@app.get("/raise-sync")
def raise_sync() -> NoReturn:
    raise ValueError("refused by the handler")


@app.get("/raise-async")
async def raise_async() -> NoReturn:
    raise LookupError("refused by the handler")


@app.get("/http-error")
def http_error() -> NoReturn:
    raise HTTPError(404, "no such item", extensions={"item_id": 7, "status": 200})


@app.get("/http-error-async")
async def http_error_async() -> NoReturn:
    raise HTTPError(418)


if __name__ == "__main__":
    app.run()
