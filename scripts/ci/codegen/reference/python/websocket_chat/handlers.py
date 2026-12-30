"""Handlers for testing_data/asyncapi_schemas/websocket_chat.json: every channel sends back what a client sends."""

from __future__ import annotations

from spikard import WebSocket

from .routes import Handlers, create_app


async def echo(socket: WebSocket) -> None:
    """Send back every message until the client disconnects."""
    async for message in socket:
        await socket.send(message)


class ApiHandlers(Handlers):
    """Echo every channel."""

    async def chat(self, socket: WebSocket) -> None:
        """Serve the `chat` channel."""
        await echo(socket)

    async def notifications(self, socket: WebSocket) -> None:
        """Serve the `notifications` channel."""
        await echo(socket)

    async def presence(self, socket: WebSocket) -> None:
        """Serve the `presence` channel."""
        await echo(socket)


app = create_app(ApiHandlers())

if __name__ == "__main__":
    app.run()
