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
  const stopped = deferred();
  const app = new App().sse(
    "/quiet",
    async function* quiet(stream) {
      try {
        yield { data: 1 };
        await new Promise((resolve) => stream.signal.addEventListener("abort", resolve));
      } finally {
        stopped.resolve(stream.signal.aborted);
      }
    },
    { onDisconnect: () => disconnected.resolve() },
  );
  await serve(app);
  const events = client.sse("/quiet");
  await take(events, 1);
  await events.close();
  await disconnected.promise;
  assert.equal(await stopped.promise, true);
});

test("an iterator that throws from return still reaches onDisconnect", { timeout: 20_000 }, async () => {
  const disconnected = deferred();
  const app = new App().sse(
    "/throws",
    () => ({
      [Symbol.asyncIterator]: () => ({
        next: async () => ({ done: false, value: { data: 1 } }),
        return: () => {
          throw new Error("cannot return");
        },
      }),
    }),
    { onDisconnect: () => disconnected.resolve() },
  );
  await serve(app);
  const events = client.sse("/throws");
  await take(events, 1);
  await events.close();
  await disconnected.promise;
});

test("a stream that is closed before its first step does not connect", async () => {
  let connections = 0;
  await serve(
    new App().sse("/once", async function* once() {
      connections += 1;
      yield { data: 1 };
    }),
  );
  const events = client.sse("/once");
  await events.close();
  assert.deepEqual(await events.next(), { done: true, value: undefined });
  assert.equal(connections, 0);
});

test("the client stops the server after a stream failed to open", async () => {
  await serve(new App());
  const events = client.sse("/missing");
  await assert.rejects(events.next());
  await client.close();
  await assert.rejects(client.websocket("/missing"));
  client = undefined;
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
