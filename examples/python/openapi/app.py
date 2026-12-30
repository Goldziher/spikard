"""Serve the project that `spikard generate openapi` wrote. The handlers are in `api/handlers.py`."""

import os

from api.handlers import app
from spikard import ServerConfig

if __name__ == "__main__":
    app.config(ServerConfig(port=int(os.environ.get("PORT", "8000")))).run()
