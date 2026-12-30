// The generated dispatcher of `user_service.json`, served by the package.

import { connect, createServer } from "node:net";
import { beforeAll, expect, test } from "vitest";
import { app, USER_ID } from "./handlers.js";

let url: string;

beforeAll(async () => {
  const port = await freePort();
  app.config({ host: "127.0.0.1", port });
  // The application has no way to stop. It ends with the process that runs this file.
  await Promise.race([app.run(), listening(port)]);
  url = `http://127.0.0.1:${port}/rpc`;
}, 30_000);

function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      const port = typeof address === "object" && address !== null ? address.port : 0;
      server.close(() => resolve(port));
    });
  });
}

/** Wait until the application accepts connections. */
async function listening(port: number): Promise<void> {
  for (;;) {
    const accepted = await new Promise<boolean>((resolve) => {
      const socket = connect(port, "127.0.0.1", () => resolve(true));
      socket.once("error", () => resolve(false));
      socket.once("connect", () => socket.destroy());
    });
    if (accepted) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
}

function send(message: unknown): Promise<Response> {
  const headers = { "content-type": "application/json" };
  return fetch(url, { method: "POST", headers, body: JSON.stringify(message) });
}

async function call(method: string, params: unknown): Promise<unknown> {
  const response = await send({ jsonrpc: "2.0", id: 1, method, params });
  expect(response.status).toBe(200);
  return response.json();
}

test("a result", async () => {
  expect(await call("users.getById", { userId: USER_ID })).toMatchObject({ result: { id: USER_ID, name: "Ada" } });
});

test("errors", async () => {
  const unknown = { userId: "00000000-0000-4000-8000-000000000001" };
  expect(await call("users.getById", unknown)).toMatchObject({ error: { code: -32001 } });
  expect(await call("users.getById", {})).toMatchObject({ error: { code: -32602 } });
  expect(await call("users.missing", {})).toMatchObject({ error: { code: -32601 } });
});

test("a notification", async () => {
  const response = await send({ jsonrpc: "2.0", method: "users.getById", params: { userId: USER_ID } });
  expect(response.status).toBe(204);
});
