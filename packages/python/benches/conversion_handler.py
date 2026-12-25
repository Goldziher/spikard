"""The handler both Python conversion benches call through the binding."""

from __future__ import annotations

from typing import Any


def handler(request: dict[str, Any]) -> dict[str, Any]:
    """Return the parsed body, and the length of the raw body in a header."""
    return {
        "content": request["body"],
        "status_code": 200,
        "headers": {"x-body-length": str(len(request["raw_body"]))},
    }
