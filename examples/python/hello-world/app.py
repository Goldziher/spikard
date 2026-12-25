"""A route that returns JSON."""

# region: app
from spikard import App

app = App()


@app.get("/hello/{name}")
async def hello(name: str) -> dict[str, str]:
    """Greet the name in the path."""
    return {"message": f"Hello, {name}!"}


if __name__ == "__main__":
    app.run()
# endregion
