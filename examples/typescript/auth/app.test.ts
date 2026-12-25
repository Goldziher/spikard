import { spawnSync } from "node:child_process";
import { createHmac, randomBytes } from "node:crypto";
import { join } from "node:path";
import { expect, test } from "vitest";
import { start } from "../support.ts";

const TOKEN_SECONDS = 60;

const secret = () => randomBytes(32).toString("hex");
const encode = (part: object) => Buffer.from(JSON.stringify(part)).toString("base64url");

function bearer(jwtSecret: string, ...roles: string[]): { authorization: string } {
  const claims = { sub: "ada", exp: Math.floor(Date.now() / 1000) + TOKEN_SECONDS, roles };
  const signed = `${encode({ alg: "HS256", typ: "JWT" })}.${encode(claims)}`;
  const signature = createHmac("sha256", jwtSecret).update(signed).digest("base64url");
  return { authorization: `Bearer ${signed}.${signature}` };
}

async function startApp(): Promise<{ url: string; jwtSecret: string; apiKey: string }> {
  const [jwtSecret, apiKey] = [secret(), secret()];
  const url = await start(import.meta.dirname, { JWT_SECRET: jwtSecret, API_KEY: apiKey });
  return { url, jwtSecret, apiKey };
}

test("a valid token reaches the handler", async () => {
  const { url, jwtSecret } = await startApp();

  const response = await fetch(`${url}/account`, { headers: bearer(jwtSecret) });

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ plan: "free" });
});

test("a missing or forged token is unauthorized", async () => {
  const { url } = await startApp();

  const missing = await fetch(`${url}/account`);
  expect(missing.status).toBe(401);
  expect(await missing.json()).toMatchObject({ title: "Missing or invalid Authorization header" });

  const forged = await fetch(`${url}/account`, { headers: bearer(secret(), "admin") });
  expect(forged.status).toBe(401);
  expect(await forged.json()).toMatchObject({ title: "JWT validation failed" });
});

test("the admin route needs the admin role", async () => {
  const { url, jwtSecret } = await startApp();

  const denied = await fetch(`${url}/admin`, { headers: bearer(jwtSecret, "member") });
  expect(denied.status).toBe(403);
  expect(await denied.json()).toMatchObject({ title: "Insufficient permissions" });

  const allowed = await fetch(`${url}/admin`, { headers: bearer(jwtSecret, "admin") });
  expect(allowed.status).toBe(200);
  expect(await allowed.json()).toEqual({ users: 3 });
});

test("the report route needs the API key", async () => {
  const { url, apiKey } = await startApp();

  const missing = await fetch(`${url}/report`);
  expect(missing.status).toBe(401);
  expect(await missing.json()).toMatchObject({ title: "Missing API key" });

  const wrong = await fetch(`${url}/report`, { headers: { "x-api-key": "wrong" } });
  expect(wrong.status).toBe(401);
  expect(await wrong.json()).toMatchObject({ title: "Invalid API key" });

  const allowed = await fetch(`${url}/report`, { headers: { "x-api-key": apiKey } });
  expect(allowed.status).toBe(200);
  expect(await allowed.json()).toEqual({ orders: 12 });
});

test("the app does not start without a secret", () => {
  const { JWT_SECRET: _jwtSecret, API_KEY: _apiKey, ...env } = process.env;

  const result = spawnSync(process.execPath, [join(import.meta.dirname, "app.ts")], {
    env,
    encoding: "utf8",
    timeout: 30_000,
  });

  expect(result.status).toBe(1);
  expect(result.stderr).toContain("JWT_SECRET");
});
