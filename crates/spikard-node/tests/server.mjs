/** The application that `server.test.mjs` starts and sends requests to. The argument is the port. */

import { createRequire } from "node:module";
import { z } from "zod";

const { App } = createRequire(import.meta.url)("../entry.cjs");

const Order = z.object({ sku: z.string(), quantity: z.number().int(), note: z.string().default("none") });

const app = new App();
app.config({ port: Number(process.argv[2]) });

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
