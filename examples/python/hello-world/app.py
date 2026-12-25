"""A route that returns JSON."""

# region: app
import os

from spikard import App, ServerConfig

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


@app.get("/hello/{name}")
async def hello(name: str) -> dict[str, str]:
    """Greet the name in the path."""
    return {"message": f"Hello, {name}!"}


if __name__ == "__main__":
    app.run()
# endregion
