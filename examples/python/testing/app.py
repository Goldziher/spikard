"""An application whose handlers can be tested directly."""

# region: app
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
# endregion
