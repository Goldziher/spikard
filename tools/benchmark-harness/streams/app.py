"""The Python app for the stream workloads. README.md lists the endpoints."""

import asyncio
import json
import os
from collections.abc import AsyncIterator

from spikard import App, ServerConfig, SseContext, SseEvent, WebSocket

app = App(ServerConfig(host="127.0.0.1", port=int(os.environ["PORT"])))
# The number of streams that have not ended. Every handler runs on the one event loop of the app.
open_streams = 0


@app.sse("/streams/sse")
async def events(context: SseContext) -> AsyncIterator[SseEvent]:
    """Stream the events that the query asks for."""
    global open_streams
    query = context.query_params
    stream, count = int(query["stream"]), int(query["events"])
    interval = int(query["interval_ms"]) / 1000
    text = "x" * int(query["bytes"])
    open_streams += 1
    try:
        for sequence in range(count):
            if sequence and interval:
                await asyncio.sleep(interval)
            data = {"stream": stream, "sequence": sequence, "text": text}
            yield SseEvent(data=data, event="token", id=str(sequence))
    finally:
        open_streams -= 1


@app.get("/streams/sse/open")
async def open_route() -> int:
    """Count the streams that have not ended."""
    return open_streams


@app.websocket("/streams/websocket")
async def echo(socket: WebSocket) -> None:
    """Return each message."""
    async for message in socket:
        await socket.send_json(json.loads(message))


if __name__ == "__main__":
    app.run()
