/** An application with a WebSocket route and a server-sent events route. */

// region: app
import { App, type SseContext, type SseEventInput, type WebSocketConnection } from "@spikard/node";

export const app = new App();
app.config({ port: Number(process.env.PORT ?? 8000) });

// Send every text and binary message back.
app.websocket("/echo", async (socket: WebSocketConnection) => {
  for await (const message of socket) {
    await socket.send(message);
  }
});

// Count from the event after the last one that the client got.
app.sse("/count", async function* count(stream: SseContext): AsyncIterable<SseEventInput> {
  const start = Number(stream.lastEventId ?? 0);
  for (let number = start + 1; number <= start + 3; number += 1) {
    yield { data: { number }, event: "count", id: String(number) };
  }
});

if (process.argv[1] === import.meta.filename) {
  await app.run();
}
// endregion
