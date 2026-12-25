"""Serve the project that `spikard generate openapi` wrote. The handlers are in `api/handlers.py`."""

from api.handlers import app

if __name__ == "__main__":
    app.run()
