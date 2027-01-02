/**
 * The application that `server.test.mjs` starts and sends requests to. The first argument is the port.
 * With `jwtAuth` or `apiKeyAuth` as the second, that authentication is set for the whole server in
 * `app.config`, and no route has options of its own.
 */

import { createRequire } from "node:module";
import { z } from "zod";
import { API_KEY, JWT_SECRET } from "./credentials.mjs";

const { App, HttpError } = createRequire(import.meta.url)("../entry.cjs");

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

app.config({ port: Number(port) });

const { jwtAuth, apiKeyAuth } = AUTHENTICATION;
app.get("/calls", calls);
app.get("/jwt", { middleware: { jwtAuth } }, protectedHandler);
app.get("/admin", { middleware: { jwtAuth, authorization: { requiredRoles: ["admin"] } } }, protectedHandler);
app.get("/api-key", { middleware: { apiKeyAuth } }, protectedHandler);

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

app.get("/http-error", () => {
  throw new HttpError(404, "no such item", { extensions: { itemId: 7, status: 200 } });
});

app.get("/http-error-async", async () => {
  throw new HttpError(418);
});

app.get("/reject", async () => {
  throw new Error("refused");
});

await app.run();
