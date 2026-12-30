"""Handlers for testing_data/asyncapi_schemas/sse_events.yaml: every channel sends one event."""

from __future__ import annotations

from collections.abc import AsyncIterator

from spikard import SseContext, SseEvent

from .routes import Handlers, create_app


async def one(stream: SseContext) -> AsyncIterator[SseEvent]:
    yield SseEvent(id="1", data={"parameters": stream.path_params})


class ApiHandlers(Handlers):
    """Send one event on every channel."""

    def user_notifications(self, stream: SseContext) -> AsyncIterator[SseEvent]:
        return one(stream)

    def system_events(self, stream: SseContext) -> AsyncIterator[SseEvent]:
        return one(stream)

    def analytics_events(self, stream: SseContext) -> AsyncIterator[SseEvent]:
        return one(stream)

    def order_updates(self, stream: SseContext) -> AsyncIterator[SseEvent]:
        return one(stream)

    def status_page(self, stream: SseContext) -> AsyncIterator[SseEvent]:
        return one(stream)


app = create_app(ApiHandlers())

if __name__ == "__main__":
    app.run()
