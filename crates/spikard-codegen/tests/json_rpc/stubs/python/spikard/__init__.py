"""What a generated JSON-RPC project uses of `spikard`, without a server."""

from typing import Any, Generic, TypeVar

T = TypeVar("T")


class Body(Generic[T]):
    """Marks the argument for the body."""


class Response:
    """An empty answer."""

    def __init__(self, status_code: int) -> None:
        self.status_code = status_code


class App:
    """Keeps the handlers for the test."""

    def __init__(self) -> None:
        self.handlers: dict[str, Any] = {}

    def post(self, path: str) -> Any:
        """Register a handler."""

        def register(handler: Any) -> Any:
            self.handlers[path] = handler
            return handler

        return register
