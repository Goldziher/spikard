import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";
import { afterAll, beforeAll, beforeEach, test, vi } from "vitest";
import { installConsumer, removeConsumer } from "./package.mjs";

let project;
let App;
let z;
let app;

beforeAll(() => {
  project = installConsumer();
  const require = createRequire(path.join(project, "package.json"));
  ({ App } = require("@spikard/node"));
  ({ z } = require("zod"));
});

afterAll(() => {
  removeConsumer(project);
});

beforeEach(() => {
  app = new App();
});

/** The native registrations: `{ builder, handler }`. */
const routes = () => app.getServiceApp()._app.routes;

/** Call the last registered handler the way the native side does. */
const call = (request) =>
  routes()
    .at(-1)
    .handler(null, { method: "POST", path: "/", headers: {}, ...request });

const assertValidationProblem = (response, loc) => {
  assert.equal(response.status_code, 422);
  assert.equal(response.headers["content-type"], "application/problem+json");
  assert.equal(response.content.type, "https://goldziher.github.io/spikard/errors/validation-error");
  assert.equal(response.content.status, 422);
  assert.equal(response.content.code, "validation_error");
  assert.deepEqual(
    response.content.errors.map((error) => error.loc),
    [loc],
  );
};

test("a body that a refinement rejects gets a 422 and does not reach the handler", async () => {
  const handler = vi.fn(async () => ({ content: "accepted" }));
  const Range = z.object({ low: z.number(), high: z.number() }).refine((range) => range.low <= range.high, {
    message: "low must not exceed high",
    path: ["low"],
  });
  app.post("/ranges", { body: Range }, handler);

  const rejected = await call({ body: { low: 2, high: 1 } });
  assertValidationProblem(rejected, ["body", "low"]);
  assert.equal(rejected.content.errors[0].msg, "low must not exceed high");
  assert.equal(handler.mock.calls.length, 0);

  const accepted = await call({ body: { low: 1, high: 2 } });
  assert.equal(accepted.status_code, 200);
  assert.equal(handler.mock.calls.length, 1);
});

test("an asynchronous refinement is awaited", async () => {
  const handler = vi.fn(() => ({}));
  const Name = z.object({ name: z.string().refine(async (name) => name !== "taken") });
  app.post("/names", { body: Name }, handler);

  assertValidationProblem(await call({ body: { name: "taken" } }), ["body", "name"]);
  assert.equal(handler.mock.calls.length, 0);
  assert.equal((await call({ body: { name: "free" } })).status_code, 200);
});

test("the core gets the input schema, and the handler the parsed value", () => {
  const Item = z.object({ name: z.string().transform((name) => name.trim()), count: z.number().default(1) });
  app.post("/items", { body: Item }, (request) => ({ content: request.body }));

  const schema = routes()[0].builder.settings.requestSchemaJson;
  assert.equal(schema.properties.name.type, "string");
  assert.deepEqual(schema.required, ["name"]);
  assert.deepEqual(call({ body: { name: " a " } }).content, { name: "a", count: 1 });
});

test("query and path schemas are sent to the core with their source and parsed", () => {
  const handler = vi.fn((request) => ({ content: { query: request.query, params: request.params } }));
  const query = z.object({
    page: z
      .number()
      .int()
      .default(1)
      .refine((page) => page !== 13),
    tags: z.array(z.string()).optional(),
  });
  app.get("/users/{id}", { query, params: z.object({ id: z.number().int() }) }, handler);

  const schema = routes()[0].builder.settings.paramsSchemaJson;
  assert.equal(schema.properties.page.source, "query");
  assert.equal(schema.properties.id.source, "path");
  assert.deepEqual(schema.required, ["id"]);

  const request = {
    path_params: { id: "7" },
    query_params: { page: 2, tags: ["1", "2"], other: "x" },
    raw_query_params: { page: ["2"], tags: ["1", "2"], other: ["x"] },
    validated_params: { id: 7, page: 2, tags: ["1", "2"] },
  };
  assert.deepEqual(call(request).content, { query: { page: 2, tags: ["1", "2"] }, params: { id: 7 } });

  const rejected = call({ ...request, validated_params: { id: 7, page: 13 } });
  assertValidationProblem(rejected, ["query", "page"]);
  assert.equal(handler.mock.calls.length, 1);
});

test("a handler reads headers, cookies and unvalidated values by name", () => {
  app.get("/users/{id}", ({ params, query, headers, cookies }) => ({ content: { params, query, headers, cookies } }));

  const request = {
    path_params: { id: "7" },
    query_params: { page: "2" },
    headers: { "x-request-source": "cli" },
    cookies: { session: "abc" },
  };
  assert.deepEqual(call(request).content, {
    params: { id: "7" },
    query: { page: "2" },
    headers: { "x-request-source": "cli" },
    cookies: { session: "abc" },
  });
});

test("one name in both the query and the path schema is refused", () => {
  const schema = z.object({ id: z.string() });
  assert.throws(() => app.get("/users/{id}", { query: schema, params: schema }, () => ({})), /both the query and/);
});

test("per-route middleware options reach the route builder", () => {
  const options = {
    cors: { allowedOrigins: ["https://example.com"] },
    compression: { gzip: true },
    bodyLimit: 1024,
    requestTimeout: 5,
    rateLimit: { requests: 10, burst: 20 },
    requestId: false,
    jwtAuth: { key: { type: "secret", secret: "a-secret-of-at-least-32-bytes-for-tests" }, leewaySecs: 0 },
    apiKeyAuth: { keys: ["key"], headerName: "X-API-Key" },
    authorization: { requiredRoles: ["admin"] },
    lifecycleHooks: { onRequest: [{ name: "audit" }] },
    openrpcSpec: { openrpc: "1.3.2" },
  };
  app.get("/secure", options, () => ({}));
  assert.deepEqual(routes()[0].builder.settings, options);
});

test("an unknown route option is refused", () => {
  assert.throws(() => app.get("/secure", { jwtauth: {} }, () => ({})), /unknown route options: jwtauth/);
  assert.equal(routes().length, 0);
});

test("every HTTP method registers, with or without options", () => {
  const methods = ["Get", "Post", "Put", "Patch", "Delete", "Head", "Options", "Connect", "Trace"];
  for (const method of methods) {
    app[method.toLowerCase()]("/short", () => ({}))[method.toLowerCase()]("/long", {}, () => ({}));
  }
  assert.deepEqual(
    routes().map(({ builder }) => builder.method),
    methods.flatMap((method) => [method, method]),
  );
  assert.throws(() => app.get("/missing"), /the handler must be a function/);
});

test("only POST, PUT, PATCH and DELETE routes declare a body", () => {
  const body = z.object({ reason: z.string() });
  for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
    app.route(method, "/items", { body }, () => ({}));
    app[method.toLowerCase()]("/items", { body }, () => ({}));
  }
  assert.equal(routes().length, 8);
  assert.ok(routes().every(({ builder }) => builder.settings.requestSchemaJson.properties.reason !== undefined));

  for (const method of ["GET", "HEAD", "OPTIONS", "CONNECT", "TRACE"]) {
    const message = new RegExp(`a ${method} route cannot declare a request body`);
    assert.throws(() => app.route(method, "/items", { body }, () => ({})), message);
    assert.throws(() => app[method.toLowerCase()]("/items", { body }, () => ({})), message);
  }
  assert.equal(routes().length, 8);
});

test("a DELETE handler gets the parsed body", () => {
  app.delete("/items/{id}", { body: z.object({ reason: z.string().trim() }) }, ({ body }) => ({ content: body }));
  assert.deepEqual(call({ method: "DELETE", body: { reason: " obsolete " } }).content, { reason: "obsolete" });
  assertValidationProblem(call({ method: "DELETE", body: { reason: 1 } }), ["body", "reason"]);
});

test("route takes the method by name and the same arguments as the verbs", () => {
  const handler = () => ({});
  app.route("GET", "/short", handler).route("PATCH", "/long", { bodyLimit: 10 }, handler);
  assert.deepEqual(
    routes().map(({ builder }) => [builder.method, builder.path, builder.settings]),
    [
      ["Get", "/short", {}],
      ["Patch", "/long", { bodyLimit: 10 }],
    ],
  );
  assert.throws(() => app.route("FETCH", "/unknown", handler), /Unknown HTTP method: FETCH/);
});

test("a handler that throws or rejects gets a 500 without the exception text", async () => {
  const log = vi.spyOn(console, "error").mockImplementation(() => {});
  const failures = [
    () => {
      throw new Error("database password");
    },
    async () => {
      throw new Error("database password");
    },
  ];
  for (const handler of failures) {
    app.get("/fail", handler);
    const response = await call({});
    assert.equal(response.status_code, 500);
    assert.equal(response.headers["content-type"], "application/problem+json");
    assert.equal(response.content.code, "internal_server_error");
    assert.doesNotMatch(JSON.stringify(response), /password/);
  }
  assert.equal(log.mock.calls.length, failures.length);
  log.mockRestore();
});

test("the server configuration reaches the core with the names it reads", () => {
  app.config({
    port: 9000,
    maxBodySize: 1024,
    rateLimit: { requests: 10, periodMs: 1000 },
    staticFiles: [{ directory: "public", routePrefix: "/static" }],
    asyncapi: { enabled: true, spec: { defaultContentType: "application/json" } },
    openapi: {
      securitySchemes: { apiToken: { type: "apiKey", location: "header", name: "X-Token" } },
    },
  });
  assert.deepEqual(app.getServiceApp()._app.configuration, {
    port: 9000,
    max_body_size: 1024,
    rate_limit: { requests: 10, period_ms: 1000 },
    static_files: [{ directory: "public", route_prefix: "/static" }],
    asyncapi: { enabled: true, spec: { defaultContentType: "application/json" } },
    openapi: {
      security_schemes: { apiToken: { type: "apiKey", in: "header", name: "X-Token" } },
    },
  });
});

test("run and intoRouter reach the native app", async () => {
  await app.run();
  await app.intoRouter();
});
