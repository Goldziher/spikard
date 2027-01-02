/** Sends requests to an `App` on a real server, which needs the compiled binding. */

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { once } from "node:events";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, test } from "vitest";
import { API_KEY, JWT_SECRET } from "./credentials.mjs";

const SERVER = fileURLToPath(new URL("server.mjs", import.meta.url));
const ATTEMPTS = 100;
const RETRY_MS = 200;
const EXPIRY_SECONDS = 600;

const servers = [];
let url;
/** The servers that set their authentication in `app.config`, by the name of the setting. */
const configured = {};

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

/** Start `server.mjs` with `args` after the port, and return its base URL. */
const startServer = async (...args) => {
  const port = await freePort();
  const base = `http://127.0.0.1:${port}`;
  const server = spawn(process.execPath, [SERVER, String(port), ...args], { env: serverEnv(), stdio: "inherit" });
  servers.push(server);
  for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
    assert.equal(server.exitCode, null, "the server exited before it accepted a connection");
    try {
      await fetch(`${base}/calls`);
      return base;
    } catch {
      await sleep(RETRY_MS);
    }
  }
  assert.fail(`no server at ${base}`);
};

beforeAll(async () => {
  url = await startServer();
  for (const setting of ["jwtAuth", "apiKeyAuth"]) {
    configured[setting] = await startServer(setting);
  }
});

afterAll(async () => {
  for (const server of servers) {
    if (server.exitCode === null) {
      const exited = once(server, "exit");
      server.kill("SIGKILL");
      await exited;
    }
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

test("an unknown key of the server configuration is a TypeError before the server listens", () => {
  const { App } = createRequire(import.meta.url)("../entry.cjs");

  assert.throws(() => new App().config({ compression: { gzipp: true } }), {
    name: "TypeError",
    message: /unknown server settings: compression\.gzipp/,
  });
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

test("a thrown HttpError is the problem of its status", async () => {
  const missing = await fetch(`${url}/http-error`);
  assert.equal(missing.status, 404);
  assert.match(missing.headers.get("content-type"), /^application\/problem\+json/u);
  assert.deepEqual(await missing.json(), {
    type: "https://goldziher.github.io/spikard/errors/not-found",
    title: "Resource Not Found",
    status: 404,
    code: "not_found",
    detail: "no such item",
    itemId: 7,
  });

  const unregistered = await (await fetch(`${url}/http-error-async`)).json();
  assert.equal(unregistered.code, "about_blank");
  assert.equal(Object.hasOwn(unregistered, "detail"), false);
});

const encode = (part) => Buffer.from(JSON.stringify(part)).toString("base64url");

const bearer = (secret, ...roles) => {
  const claims = { sub: "tester", exp: Math.floor(Date.now() / 1000) + EXPIRY_SECONDS, roles };
  const signed = `${encode({ alg: "HS256", typ: "JWT" })}.${encode(claims)}`;
  return { authorization: `Bearer ${signed}.${createHmac("sha256", secret).update(signed).digest("base64url")}` };
};

const protectedCalls = async (base) => (await (await fetch(`${base}/calls`)).json()).calls;

/** Send each case in turn. The protected handler must run for a 200 and for no other status. */
const assertAccess = async (base, path, cases) => {
  for (const [name, headers, status] of cases) {
    const before = await protectedCalls(base);
    const response = await fetch(base + path, { headers });
    assert.equal(response.status, status, `${path}: ${name}`);
    assert.equal(await protectedCalls(base), before + (status === 200 ? 1 : 0), `${path}: ${name}`);
  }
};

const jwtCases = () => [
  ["no token", {}, 401],
  ["a token with a wrong signature", bearer("another-secret-of-at-least-32-bytes"), 401],
  ["a valid token", bearer(JWT_SECRET), 200],
];

const apiKeyCases = () => [
  ["no key", {}, 401],
  ["a wrong key", { "x-api-key": "wrong" }, 401],
  ["the right key", { "x-api-key": API_KEY }, 200],
];

test("a route with jwtAuth needs a valid token", async () => {
  await assertAccess(url, "/jwt", jwtCases());
});

test("a route with apiKeyAuth needs the key", async () => {
  await assertAccess(url, "/api-key", apiKeyCases());
});

test("a route with authorization refuses a valid token without the role", async () => {
  await assertAccess(url, "/admin", [
    ["no token", {}, 401],
    ["a token without the role", bearer(JWT_SECRET, "member"), 403],
    ["a token with the role", bearer(JWT_SECRET, "admin"), 200],
  ]);
});

test("jwtAuth in the server configuration needs a valid token", async () => {
  await assertAccess(configured.jwtAuth, "/protected", jwtCases());
});

test("apiKeyAuth in the server configuration needs the key", async () => {
  await assertAccess(configured.apiKeyAuth, "/protected", apiKeyCases());
});
