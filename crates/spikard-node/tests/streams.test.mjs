/** WebSocket and server-sent events routes against a real server. Needs the compiled binding. */

import assert from "node:assert/strict";
import { afterEach, test } from "vitest";
import { App, TestClient } from "../entry.mjs";

let client;

afterEach(async () => {
  await client?.close();
  client = undefined;
});

const serve = async (app) => {
  client = await TestClient.fromApp(app);
  return client;
};

const deferred = () => {
  let resolve;
  const promise = new Promise((settle) => (resolve = settle));
  return { promise, resolve };
};

const take = async (events, count) => {
  const taken = [];
  for (let step = 0; step < count; step += 1) {
    const { value, done } = await events.next();
    assert.equal(done, false);
    taken.push(value);
  }
  return taken;
};

const tickers = () =>
  new App().sse("/ticks/{name}", async function* ticks(stream) {
    const start = Number(stream.lastEventId ?? 0);
    for (let number = start + 1; number <= start + 3; number += 1) {
      yield { data: { name: stream.pathParams.name, number }, event: "tick", id: String(number), retry: 500 };
    }
  });

test("an event stream sends events with type, ID, data and retry", async () => {
  await serve(tickers());
  const events = await take(client.sse("/ticks/a"), 3);
  assert.deepEqual(
    events.map((event) => [event.event, event.id, event.retry, JSON.parse(event.data)]),
    [1, 2, 3].map((number) => ["tick", String(number), 500, { name: "a", number }]),
  );
});

test("concurrent clients get their own stream, and Last-Event-ID resumes one", async () => {
  await serve(tickers());
  const [first, second] = await Promise.all([
    take(client.sse("/ticks/a"), 3),
    take(client.sse("/ticks/b", { "last-event-id": "7" }), 3),
  ]);
  assert.deepEqual(
    first.map((event) => JSON.parse(event.data).name),
    ["a", "a", "a"],
  );
  assert.deepEqual(
    second.map((event) => event.id),
    ["8", "9", "10"],
  );
});

test("a client that disconnects stops the producer", { timeout: 20_000 }, async () => {
  const disconnected = deferred();
  const app = new App().sse(
    "/quiet",
    async function* quiet(stream) {
      yield { data: 1 };
      await new Promise((resolve) => stream.signal.addEventListener("abort", resolve));
    },
    { onDisconnect: () => disconnected.resolve() },
  );
  await serve(app);
  const events = client.sse("/quiet");
  await take(events, 1);
  await events.close();
  await disconnected.promise;
});

test("a WebSocket echoes text and binary messages and pushes its own", async () => {
  const app = new App().websocket("/echo", async (socket) => {
    await socket.sendText("welcome");
    for await (const message of socket) {
      await socket.send(message);
    }
  });
  await serve(app);
  const socket = await client.websocket("/echo");
  assert.equal(await socket.receiveText(), "welcome");
  await socket.sendText("hello");
  assert.equal(await socket.receiveText(), "hello");
  await socket.sendBytes(new Uint8Array([0, 1, 255]));
  assert.deepEqual(await socket.receive(), Buffer.from([0, 1, 255]));
});

test("the handler closes with its own code", async () => {
  const app = new App().websocket("/bye", async (socket) => {
    await socket.close(4001, "done");
  });
  await serve(app);
  const socket = await client.websocket("/bye");
  assert.equal(await socket.receive(), undefined);
  assert.deepEqual([socket.closeCode, socket.closeReason], [4001, "done"]);
});

test("the handler learns the close code of the client", async () => {
  const closed = deferred();
  const app = new App().websocket("/chat", async (socket) => {
    for await (const _message of socket) {
      // Nothing is expected.
    }
    closed.resolve([socket.closeCode, socket.closeReason]);
  });
  await serve(app);
  const socket = await client.websocket("/chat");
  await socket.close(4002, "leaving");
  assert.deepEqual(await closed.promise, [4002, "leaving"]);
});

test("a path without a route does not upgrade", async () => {
  await serve(new App());
  await assert.rejects(client.websocket("/echo"));
});
