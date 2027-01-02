/**
 * The application that `server.test.mjs` starts and sends requests to. The first argument is the port.
 * With `jwtAuth` or `apiKeyAuth` as the second, that authentication is set for the whole server in
 * `app.config`, and no route has options of its own.
 */

import { createHash } from "node:crypto";
import { createRequire } from "node:module";
import { z } from "zod";
import { API_KEY, JWT_SECRET } from "./credentials.mjs";

const require = createRequire(import.meta.url);
const { App } = require("../entry.cjs");
const { Method, RouteBuilder } = require("../service.cjs");

const Order = z.object({ sku: z.string(), quantity: z.number().int(), note: z.string().default("none") });

const AUTHENTICATION = {
  jwtAuth: { key: { type: "secret", secret: JWT_SECRET } },
  apiKeyAuth: { keys: [API_KEY] },
};
const [port, serverWide] = process.argv.slice(2);

const app = new App();
/** How often a protected handler ran. */
let protectedCalls = 0;
const protectedHandler = () => {
  protectedCalls += 1;
  return { content: { protected: true } };
};
const calls = () => ({ content: { calls: protectedCalls } });

if (serverWide !== undefined) {
  app.config({ port: Number(port), [serverWide]: AUTHENTICATION[serverWide], publicRoutes: ["/calls"] });
  app.get("/protected", protectedHandler);
  app.get("/calls", calls);
  await app.run();
  process.exit(0);
}

// The default limit of a request body is 1 MiB, and `server.test.mjs` sends more to `/raw`.
app.config({ port: Number(port), maxBodySize: 2 * 1024 * 1024 });

const { jwtAuth, apiKeyAuth } = AUTHENTICATION;
app.get("/calls", calls);
app.get("/jwt", { middleware: { jwtAuth } }, protectedHandler);
app.get("/admin", { middleware: { jwtAuth, authorization: { requiredRoles: ["admin"] } } }, protectedHandler);
app.get("/api-key", { middleware: { apiKeyAuth } }, protectedHandler);

app.getServiceApp().registerRoute(new RouteBuilder(Method.Post, "/raw"), (_error, { raw_body }) => ({
  status_code: 200,
  headers: {},
  content: {
    isArray: Array.isArray(raw_body),
    length: raw_body.length,
    sha256: createHash("sha256").update(Buffer.from(raw_body)).digest("hex"),
  },
}));

app.post("/orders", { body: Order }, async ({ body }) => ({ content: body }));

app.get(
  "/items/{id}",
  { params: z.object({ id: z.number().int() }), query: z.object({ limit: z.number().int().default(10) }) },
  ({ params, query, headers, cookies }) => ({
    content: { params, query, source: headers["x-request-source"] ?? null, session: cookies.session ?? null },
  }),
);

app.delete("/items/{id}", { body: z.object({ reason: z.string() }) }, ({ params, body }) => ({
  content: { id: params.id, reason: body.reason },
}));

app.get("/teapot", () => ({ statusCode: 418, headers: { "x-kind": "teapot" }, content: "short and stout" }));

app.get("/throw", () => {
  throw new Error("refused");
});

app.get("/reject", async () => {
  throw new Error("refused");
});

await app.run();
