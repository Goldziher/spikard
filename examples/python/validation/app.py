"""A request body checked against the schema of a Python type."""

# region: app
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
# endregion
