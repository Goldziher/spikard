"""An application with a WebSocket route and a server-sent events route."""

# region: app
import os
from collections.abc import AsyncIterator

from spikard import App, ServerConfig, SseContext, SseEvent, WebSocket

app = App(ServerConfig(port=int(os.environ.get("PORT", "8000"))))


@app.websocket("/echo")
async def echo(socket: WebSocket) -> None:
    """Send every text and binary message back."""
    async for message in socket:
        await socket.send(message)


@app.sse("/count")
async def count(stream: SseContext) -> AsyncIterator[SseEvent]:
    """Count from the event after the last one that the client got."""
    start = int(stream.last_event_id or 0)
    for number in range(start + 1, start + 4):
        yield SseEvent(data={"number": number}, event="count", id=str(number))


if __name__ == "__main__":
    app.run()
# endregion
