/**
 * A project that `spikard generate openapi` writes refuses requests without credentials. The project
 * is the snapshot for `testing_data/openapi_schemas/security_3_1.yaml`. Needs the compiled binding.
 */

import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHmac } from "node:crypto";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { afterAll, beforeAll, test } from "vitest";

const PACKAGE = fileURLToPath(new URL("..", import.meta.url));
const PROJECTS = path.join(PACKAGE, "../spikard-codegen/tests/fixtures/security_projects");
const SECRET = "a-test-secret-of-at-least-32-bytes";
const KEY = { "X-Reports-Key": "report-key" };
const ATTEMPTS = 100;
const RETRY_MS = 200;
const EXPIRY_SECONDS = 600;

const SERVER = `
import { handlers, security } from "./handlers.ts";
import { createApp } from "./routes.ts";

const answer = async () => ({ content: { ok: true } });
const operations = Object.keys(handlers).filter((name) => !name.startsWith("authorize"));
const answers = {
  ...handlers,
  ...Object.fromEntries(operations.map((name) => [name, answer])),
  authorizeOidc: async ({ headers }, scopes) => (headers.authorization && scopes[0] === "profile" ? 200 : 401),
  authorizePartnerKey: async ({ query }) => {
    if (query.partner_key === undefined) return 401;
    return String(query.partner_key) === "good" ? 200 : 403;
  },
  authorizeClientCertificate: async () => 500,
};
const app = createApp(answers, security);
app.config({ host: "127.0.0.1", port: Number(process.env.PORT) });
await app.run();
`;

let project;
let server;
let url;

const encode = (part) => Buffer.from(JSON.stringify(part)).toString("base64url");

const token = (...roles) => {
  const claims = { sub: "tester", exp: Math.floor(Date.now() / 1000) + EXPIRY_SECONDS, roles };
  const signed = `${encode({ alg: "HS256", typ: "JWT" })}.${encode(claims)}`;
  return { Authorization: `Bearer ${signed}.${createHmac("sha256", SECRET).update(signed).digest("base64url")}` };
};

const freePort = async () => {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const { port } = probe.address();
  probe.close();
  await once(probe, "close");
  return port;
};

const writeProject = () => {
  const directory = realpathSync(mkdtempSync(path.join(tmpdir(), "spikard-security-")));
  for (const name of ["models", "routes", "handlers"]) {
    // Node runs the files as they are, so an import has to name the file with the types.
    const code = readFileSync(path.join(PROJECTS, `typescript.${name}.ts.txt`), "utf8").replaceAll('.js";', '.ts";');
    writeFileSync(path.join(directory, `${name}.ts`), code);
  }
  writeFileSync(path.join(directory, "server.mjs"), SERVER);
  writeFileSync(path.join(directory, "package.json"), '{ "type": "module" }');
  const modules = path.join(directory, "node_modules");
  mkdirSync(path.join(modules, "@spikard"), { recursive: true });
  symlinkSync(PACKAGE, path.join(modules, "@spikard", "node"), "junction");
  const zod = createRequire(import.meta.url).resolve("zod/package.json");
  symlinkSync(path.dirname(zod), path.join(modules, "zod"), "junction");
  return directory;
};

const start = (env, options) => [
  process.execPath,
  ["--experimental-strip-types", "server.mjs"],
  { cwd: project, env: { ...process.env, ...env }, ...options },
];

beforeAll(async () => {
  project = writeProject();
  const port = await freePort();
  url = `http://127.0.0.1:${port}`;
  const env = {
    PORT: String(port),
    BEARER_AUTH_JWT_SECRET: SECRET,
    API_KEY_KEYS: "report-key,second-key",
  };
  server = spawn(...start(env, { stdio: "inherit" }));
  for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
    assert.equal(server.exitCode, null, "the server exited before it accepted a connection");
    try {
      await fetch(`${url}/health`);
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
  if (project !== undefined) {
    rmSync(project, { recursive: true, force: true });
  }
});

test("an operation needs its credentials", async () => {
  for (const [target, headers, status] of [
    ["/health", {}, 200],
    ["/feed", {}, 200],
    ["/me", {}, 401],
    ["/me", KEY, 401],
    ["/me", token(), 200],
    ["/admin", token(), 403],
    ["/admin", token("admin"), 200],
    ["/reports", {}, 401],
    ["/reports", { "X-Reports-Key": "another" }, 401],
    ["/reports", KEY, 200],
    ["/either", {}, 401],
    ["/either", KEY, 200],
    ["/oidc?partner_key=good", {}, 401],
    ["/oidc", token(), 401],
    ["/oidc?partner_key=bad", token(), 403],
    ["/oidc?partner_key=good", token(), 200],
    ["/mtls", {}, 401],
    ["/basic", token(), 401],
  ]) {
    const response = await fetch(url + target, { headers });
    assert.equal(response.status, status, `${target} with ${Object.keys(headers)}`);
  }
});

test("two schemes are needed together", async () => {
  for (const [headers, status] of [
    [token(), 401],
    [KEY, 401],
    [{ ...token(), ...KEY }, 200],
  ]) {
    const response = await fetch(`${url}/reports/7`, {
      method: "PUT",
      headers: { "content-type": "application/json", ...headers },
      body: JSON.stringify({ ok: true }),
    });
    assert.equal(response.status, status);
  }
});

test("the application does not start without a secret", () => {
  const { status, stderr } = spawnSync(...start({ BEARER_AUTH_JWT_SECRET: "" }, { encoding: "utf8" }));
  assert.notEqual(status, 0);
  assert.match(stderr, /set the environment variable BEARER_AUTH_JWT_SECRET/);
});
