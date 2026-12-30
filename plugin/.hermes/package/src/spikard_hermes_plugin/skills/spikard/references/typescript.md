<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:441510edc326a3410d3921e990f825573498d778a28c18c90ba63202d2452201
Source-Hash: blake3:a978e6f95c9c56773bac580db4fa31853096e661fce71f5256492f5f7aeffd93
Schema-Version: v1
-->

# TypeScript

```bash
npm install @spikard/node zod
```

The package is `@spikard/node`. A program is an ES module. Node.js 22.18 or later runs it without a build: `node app.ts`. It listens on `http://127.0.0.1:8000`.

## Handler

<!-- example: typescript/hello-world/app -->

```typescript
import { App, serverConfigDefault } from "@spikard/node";

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.get("/hello/{name}", async (request) => {
  return { content: { message: `Hello, ${request.params.name}!` } };
});

await app.run();
```

- `app.get`, `app.post`, `app.put`, `app.patch`, `app.delete`, `app.head` and `app.options` take the path, an optional configuration of the route, and the handler.
- The handler gets one request with `body`, `params`, `query`, `headers` and `cookies`. Path and query parameters are strings: convert and check them.
- It returns `{ statusCode, content, headers }`. Every field is optional, and the status is 200 by default. A value without `content` gives an empty body.

## Validation

<!-- example: typescript/validation/app -->

```typescript
import { App, serverConfigDefault } from "@spikard/node";
import { z } from "zod";

const Order = z.object({
  item: z.string().min(2),
  quantity: z.number().int().min(1).max(100),
});

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

// An invalid body gets a 422 response and never reaches the handler.
app.post("/orders", { body: Order }, async (request) => {
  const { item, quantity } = request.body;
  return { statusCode: 201, content: { item, quantity } };
});

await app.run();
```

Only `body` is validated. The options `query` and `params` of a route have no effect yet.

## Authentication

<!-- example: typescript/auth/app -->

```typescript
import { App, serverConfigDefault } from "@spikard/node";

function requiredEnv(name: string): string {
  const value = process.env[name];
  if (!value) {
    console.error(`set the ${name} environment variable`);
    process.exit(1);
  }
  return value;
}

// The secret needs at least 32 bytes.
const jwtAuth = { key: { type: "secret", secret: requiredEnv("JWT_SECRET") } };
const apiKeyAuth = { keys: [requiredEnv("API_KEY")], headerName: "x-api-key" };
const authorization = { requiredRoles: ["admin"] };

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.get("/account", { jwtAuth }, () => ({ content: { plan: "free" } }));

app.get("/admin", { jwtAuth, authorization }, () => ({ content: { users: 3 } }));

app.get("/report", { apiKeyAuth }, () => ({ content: { orders: 12 } }));

await app.run();
```

An older version of the package ignores these options. Send a request without a token to each protected route, and expect a 401, before you rely on them.

The configuration of a route also takes `cors`, `compression`, `bodyLimit`, `requestTimeout`, `rateLimit` and `requestId`.

## Configuration

`app.config({ host: "0.0.0.0", port: 8080 })` before `app.run()` sets the address.

## Errors

<!-- example: typescript/error-handling/app -->

```typescript
import { App, serverConfigDefault } from "@spikard/node";

const orders = new Map([
  ["1", "open"],
  ["2", "shipped"],
]);

function problem(status: number, type: string, title: string, detail: string) {
  return {
    statusCode: status,
    headers: { "content-type": "application/problem+json" },
    content: { type, title, status, detail },
  };
}

function notFound() {
  return problem(404, "https://example.com/problems/no-order", "Order Not Found", "There is no such order");
}

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

// A handler that answers with bodies of different shapes needs the explicit response type `unknown`.
app.get<unknown>("/orders/{order_id}", async (request) => {
  const status = orders.get(request.params.order_id ?? "");
  if (status === undefined) {
    return notFound();
  }
  return { content: { status } };
});

app.delete<unknown>("/orders/{order_id}", async (request) => {
  const status = orders.get(request.params.order_id ?? "");
  if (status === undefined) {
    return notFound();
  }
  if (status === "shipped") {
    return problem(
      409,
      "https://example.com/problems/order-shipped",
      "Order Already Shipped",
      "A shipped order cannot be cancelled",
    );
  }
  return { content: { status: "cancelled" } };
});

await app.run();
```

## Tests

Keep the handlers in a module that does not start the server, here `handlers.ts`:

<!-- example: typescript/testing/handlers -->

```typescript
import { z } from "zod";

export const Numbers = z.object({ numbers: z.array(z.number()) });

export async function add(request: { body: z.infer<typeof Numbers> }) {
  return { content: { sum: request.body.numbers.reduce((sum, value) => sum + value, 0) } };
}
```

The program registers them:

<!-- example: typescript/testing/app -->

```typescript
import { App, serverConfigDefault } from "@spikard/node";
import { add, Numbers } from "./handlers.ts";

const app = new App();
const config = serverConfigDefault();
config.port = Number(process.env.PORT ?? 8000);
app.config(config);

app.post("/sum", { body: Numbers }, add);

await app.run();
```

The package exports a `TestClient`, but it cannot be created for an application and has no method for HTTP routes. To test a route, start the program on a free port.

<!-- example: typescript/testing/test -->

```typescript
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:net";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { expect, onTestFinished, test } from "vitest";
import { add } from "./handlers.ts";

test("the handler adds the numbers", async () => {
  expect(await add({ body: { numbers: [1, 2, 3] } })).toEqual({ content: { sum: 6 } });
});

async function freePort(): Promise<number> {
  const probe = createServer().listen(0, "127.0.0.1");
  await once(probe, "listening");
  const address = probe.address();
  probe.close();
  await once(probe, "close");
  if (address === null || typeof address === "string") {
    throw new Error("no port");
  }
  return address.port;
}

async function startApp(): Promise<string> {
  const port = await freePort();
  const app = spawn(process.execPath, [join(import.meta.dirname, "app.ts")], {
    env: { ...process.env, PORT: String(port) },
    stdio: "inherit",
  });
  const exited = once(app, "exit");
  onTestFinished(async () => {
    app.kill();
    await exited;
  });

  const url = `http://127.0.0.1:${port}`;
  for (let attempt = 0; attempt < 300; attempt += 1) {
    if (app.exitCode !== null) {
      throw new Error(`the app exited with ${app.exitCode} before it was ready`);
    }
    try {
      await (await fetch(url)).text();
      return url;
    } catch {
      await sleep(100);
    }
  }
  throw new Error("the app did not start in time");
}

test("the route adds the numbers", async () => {
  const url = await startApp();

  const response = await fetch(`${url}/sum`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ numbers: [4, 5] }),
  });

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ sum: 9 });
});
```
