/** Sends requests to an `App` on a real server, which needs the compiled binding. */

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, test } from "vitest";

const SERVER = fileURLToPath(new URL("server.mjs", import.meta.url));
const ATTEMPTS = 100;
const RETRY_MS = 200;

let server;
let url;

/** The environment of a server process. SPIKARD_SERVER_PORT would override the configured port. */
const serverEnv = () => {
  const { SPIKARD_SERVER_PORT: _, ...env } = process.env;
  return env;
};

const freePort = async () => {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const { port } = probe.address();
  probe.close();
  await once(probe, "close");
  return port;
};

beforeAll(async () => {
  const port = await freePort();
  url = `http://127.0.0.1:${port}`;
  server = spawn(process.execPath, [SERVER, String(port)], { env: serverEnv(), stdio: "inherit" });
  for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
    assert.equal(server.exitCode, null, "the server exited before it accepted a connection");
    try {
      await fetch(`${url}/teapot`);
      return;
    } catch {
      await sleep(RETRY_MS);
    }
  }
  assert.fail(`no server at ${url}`);
});

afterAll(async () => {
  if (server?.exitCode === null) {
    const exited = once(server, "exit");
    server.kill("SIGKILL");
    await exited;
  }
});

const postOrder = (order) =>
  fetch(`${url}/orders`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(order),
  });

const errorLocations = async (response) => (await response.json()).errors.map((error) => error.loc).sort();

test("an asynchronous handler receives the parsed body", async () => {
  const response = await postOrder({ sku: "a-1", quantity: 2 });
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { sku: "a-1", quantity: 2, note: "none" });
});

test("the core rejects a body that the derived schema excludes", async () => {
  for (const [order, field] of [
    [{ sku: "a-1" }, "quantity"],
    [{ sku: "a-1", quantity: "two" }, "quantity"],
    [{ sku: 1, quantity: 2 }, "sku"],
  ]) {
    const response = await postOrder(order);
    assert.equal(response.status, 422);
    assert.deepEqual(await errorLocations(response), [["body", field]]);
  }
});

test("the code of a 422 response is the exported problem code", async () => {
  const { ProblemCode, problemCodeDetails } = createRequire(import.meta.url)("../entry.cjs");
  const response = await postOrder({ sku: "a-1" });
  const problem = await response.json();
  assert.equal(problem.code, ProblemCode.ValidationError);
  assert.equal(response.status, problemCodeDetails[ProblemCode.ValidationError].status);
  assert.equal(problem.type, problemCodeDetails[ProblemCode.ValidationError].typeUri);
});

test("path, query, header and cookie values reach the handler", async () => {
  const headers = { "X-Request-Source": "cli", Cookie: "session=abc" };
  const response = await fetch(`${url}/items/7?limit=3`, { headers });
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    params: { id: 7 },
    query: { limit: 3 },
    source: "cli",
    session: "abc",
  });
});

test("a missing query value takes the default of the schema", async () => {
  const response = await fetch(`${url}/items/7`);
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), {
    params: { id: 7 },
    query: { limit: 10 },
    source: null,
    session: null,
  });
});

test("the core rejects parameters that the derived schema excludes", async () => {
  const response = await fetch(`${url}/items/seven?limit=many`);
  assert.equal(response.status, 422);
  assert.deepEqual(await errorLocations(response), [
    ["path", "id"],
    ["query", "limit"],
  ]);
});

test("a DELETE body is validated and reaches the handler", async () => {
  const remove = (body) =>
    fetch(`${url}/items/7`, {
      method: "DELETE",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  const response = await remove({ reason: "obsolete" });
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { id: "7", reason: "obsolete" });

  const rejected = await remove({ reason: 7 });
  assert.equal(rejected.status, 422);
  assert.deepEqual(await errorLocations(rejected), [["body", "reason"]]);
});

test("the native module has every name the package entry exports", () => {
  const entry = createRequire(import.meta.url)("../entry.cjs");
  const names = Object.keys(entry);
  assert.ok(names.length > 1);
  assert.deepEqual(
    names.filter((name) => entry[name] === undefined),
    [],
  );
});

test("a native error has the properties that index.d.ts declares", () => {
  const { port } = new URL(url);
  const second = spawnSync(process.execPath, [SERVER, port], { env: serverEnv(), encoding: "utf8", timeout: 30_000 });
  assert.equal(second.status, 1, second.stderr);
  assert.match(second.stderr, /\bkind: 'Server'/);
  assert.match(second.stderr, /\berrorCode: \d/);
  assert.doesNotMatch(second.stderr, /alef:error-info/);
});

test("the status, the headers and the content of a response are sent", async () => {
  const response = await fetch(`${url}/teapot`);
  assert.equal(response.status, 418);
  assert.equal(response.headers.get("x-kind"), "teapot");
  assert.equal(await response.text(), "short and stout");
});

test("a handler that throws or rejects gives a fixed problem and the server keeps running", async () => {
  for (const path of ["/throw", "/reject"]) {
    const failed = await fetch(url + path);
    assert.equal(failed.status, 500);
    assert.doesNotMatch(await failed.text(), /refused/);
    assert.equal((await fetch(`${url}/items/7`)).status, 200);
  }
});
