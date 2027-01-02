"""A route that gets its dependencies from the application."""

# region: app
import os
import uuid

from spikard import App, ServerConfig

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))
app.provide("app_name", "orders")
app.provide("request_token", lambda: uuid.uuid4().hex, scope="request")


@app.get("/stats")
def stats(app_name: str, request_token: str) -> dict[str, str]:
    """Answer with one dependency of the application and one of the request."""
    return {"app": app_name, "token": request_token}


if __name__ == "__main__":
    app.run()
# endregion
