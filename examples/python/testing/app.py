"""An application whose handlers can be tested directly."""

# region: app
from msgspec import Struct
from spikard import App, Body

app = App()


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
