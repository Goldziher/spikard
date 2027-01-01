// region: test
import { TestClient } from "@spikard/node";
import { afterAll, beforeAll, expect, test } from "vitest";
import { app } from "./app.ts";

let client: TestClient;

beforeAll(async () => {
  client = await TestClient.fromApp(app);
});

afterAll(() => client.close());

test("the WebSocket echoes", async () => {
  const socket = await client.websocket("/echo");
  await socket.sendText("hello");

  expect(await socket.receiveText()).toBe("hello");
  await socket.close();
});

test("the stream counts on", async () => {
  for await (const event of client.sse("/count", { "last-event-id": "4" })) {
    expect(event.id).toBe("5");
    expect(JSON.parse(event.data)).toEqual({ number: 5 });
    return;
  }
  expect.unreachable("the stream ended without an event");
});
// endregion
