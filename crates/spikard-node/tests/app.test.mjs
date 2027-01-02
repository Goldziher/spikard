import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
  const middleware = {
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
  app.get("/secure", { middleware }, () => ({}));
  assert.deepEqual(routes()[0].builder.settings, middleware);
});

test("an unknown route option is refused", () => {
  assert.throws(() => app.get("/secure", { jwtauth: {} }, () => ({})), /unknown route options: jwtauth/);
  assert.throws(
    () => app.get("/secure", { middleware: { jwtauth: {} } }, () => ({})),
    /unknown route options: middleware\.jwtauth/,
  );
  assert.throws(
    () => app.get("/secure", { jwtAuth: {} }, () => ({})),
    /unknown route options: jwtAuth; middleware settings go in "middleware"/,
  );
  assert.equal(routes().length, 0);
});

test("a route option of another type is refused with its name", () => {
  for (const [options, message] of [
    [{ middleware: { bodyLimit: "1024" } }, 'route option "middleware.bodyLimit" must be a non-negative integer'],
    [{ middleware: { requestTimeout: -1 } }, 'route option "middleware.requestTimeout" must be a non-negative integer'],
    [{ middleware: { requestId: "false" } }, 'route option "middleware.requestId" must be a boolean'],
    [{ middleware: { jwtAuth: "a-secret-value" } }, 'route option "middleware.jwtAuth" must be an object'],
    [{ middleware: { apiKeyAuth: null } }, 'route option "middleware.apiKeyAuth" must be an object'],
    [
      { middleware: { authorization: { requiredRoles: "admin" } } },
      'route option "middleware.authorization.requiredRoles" must be an array',
    ],
    [
      { middleware: { authorization: { requiredRole: ["admin"] } } },
      "unknown route options: middleware.authorization.requiredRole",
    ],
    [{ body: { type: "object" } }, 'route option "body" must be a zod schema'],
    [{ middleware: null }, 'route option "middleware" must be an object'],
  ]) {
    assert.throws(() => app.post("/secure", options, () => ({})), {
      name: "TypeError",
      message: `POST /secure: ${message}`,
    });
  }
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
  app.route("GET", "/short", handler).route("PATCH", "/long", { middleware: { bodyLimit: 10 } }, handler);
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

/**
 * The interfaces, enums and object unions of a declaration file of the installed package, so the tests
 * below fail when `index.d.ts` gains a setting that `App` does not know.
 */
function declarations(file) {
  const root = path.join(project, "node_modules", "@spikard", "node");
  const source = readFileSync(path.join(root, file), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  const fields = (body) =>
    [...body.matchAll(/(\w+)\??: ([^;{}]+)(?=;| \}|$)/gm)].map(([, name, type]) => [name, type.trim()]);
  return {
    interfaces: new Map(
      [...source.matchAll(/export interface (\w+) \{(.*?)\n\}/gs)].map(([, name, body]) => [name, fields(body)]),
    ),
    enums: new Map(
      [...source.matchAll(/export declare enum (\w+) \{.*?= "([^"]*)"/gs)].map(([, name, value]) => [name, value]),
    ),
    unions: new Map(
      [...source.matchAll(/export type (\w+) =\s*(\| \{.*?\});\n/gs)].map(([, name, body]) => [
        name,
        [...body.matchAll(/\{([^{}]*)\}/g)].map(([, variant]) => fields(variant)),
      ]),
    ),
  };
}

/** The most variants of one union in `index.d.ts`. */
const VARIANTS = 3;

/** A value of the declared `type`; `variant` chooses the member of each union. */
function sample(types, type, variant) {
  if (type === "string") return "text";
  if (type === "number") return 1;
  if (type === "boolean") return true;
  if (type === "JsonValue") return { anyName: 1 };
  if (type.startsWith('"')) return JSON.parse(type);
  const list = /^Array<(.+)>$/.exec(type);
  if (list) return [sample(types, list[1], variant)];
  const map = /^Record<string, (.+)>$/.exec(type);
  if (map) return { entry: sample(types, map[1], variant) };
  if (types.enums.has(type)) return types.enums.get(type);
  const union = types.unions.get(type);
  const members = union ? union[variant % union.length] : types.interfaces.get(type);
  assert.ok(members, `the test cannot read the type ${type}`);
  return Object.fromEntries(members.map(([name, member]) => [name, sample(types, member, variant)]));
}

/** Every way to get one name or one type wrong: `{ value, at, unknown }`, where `at` names the setting. */
function mistakes(types, type, variant, at) {
  if (type === "JsonValue") return [];
  const value = sample(types, type, variant);
  const wrap = (entry, wrapper) => ({ ...entry, value: wrapper(entry.value) });
  const list = /^Array<(.+)>$/.exec(type);
  if (list) {
    const items = mistakes(types, list[1], variant, `${at}[0]`).map((item) => wrap(item, (wrong) => [wrong]));
    return [{ value: {}, at }, ...items];
  }
  const map = /^Record<string, (.+)>$/.exec(type);
  if (map) {
    const entries = mistakes(types, map[1], variant, `${at}.entry`);
    return [{ value: 1, at }, ...entries.map((item) => wrap(item, (wrong) => ({ entry: wrong })))];
  }
  if (typeof value !== "object") return [{ value: typeof value === "string" ? 1 : "1", at }];
  const union = types.unions.get(type);
  const members = union ? union[variant % union.length] : types.interfaces.get(type);
  const prefix = at === "" ? "" : `${at}.`;
  return [
    ...(at === "" ? [] : [{ value: 1, at }]),
    { value: { ...value, misspelled: 1 }, at: `${prefix}misspelled`, unknown: true },
    ...members.flatMap(([name, member]) =>
      mistakes(types, member, variant, `${prefix}${name}`).map((item) =>
        wrap(item, (wrong) => ({ ...value, [name]: wrong })),
      ),
    ),
  ];
}

test("config takes every setting of index.d.ts and names a wrong one", () => {
  const types = declarations("index.d.ts");
  for (let variant = 0; variant < VARIANTS; variant += 1) {
    app.config(sample(types, "ServerConfig", variant));
    for (const { value, at, unknown } of mistakes(types, "ServerConfig", variant, "")) {
      const message = unknown ? `unknown server settings: ${at}` : `server setting "${at}" must be`;
      assert.throws(
        () => app.config(value),
        (error) => error instanceof TypeError && error.message.startsWith(message),
        message,
      );
    }
  }
});

test("a route takes every middleware setting of the types and names a wrong one", () => {
  const types = declarations("index.d.ts");
  const options = declarations("app.d.ts").interfaces.get("RouteMiddleware");
  assert.equal(options.length, 13);
  for (const [option, type] of options) {
    for (let variant = 0; variant < VARIANTS; variant += 1) {
      app.get("/all", { middleware: { [option]: sample(types, type, variant) } }, () => ({}));
      const registered = routes().length;
      for (const { value, at, unknown } of mistakes(types, type, variant, option)) {
        const message = unknown ? `unknown route options: middleware.${at}` : `route option "middleware.${at}" must be`;
        assert.throws(
          () => app.get("/all", { middleware: { [option]: value } }, () => ({})),
          (error) => error instanceof TypeError && error.message.startsWith(`GET /all: ${message}`),
          message,
        );
      }
      assert.equal(routes().length, registered);
    }
  }
});

test("the constructor takes the server configuration", () => {
  const configured = new App({ config: { port: 9000 } });
  assert.deepEqual(configured.getServiceApp()._app.configuration, { port: 9000 });
  for (const [options, message] of [
    [{ port: 9000 }, "unknown application options: port"],
    [{ config: { prot: 9000 } }, "unknown server settings: prot"],
    [{ config: null }, "the server configuration must be an object"],
    [null, "the application options must be an object"],
  ]) {
    assert.throws(() => new App(options), { name: "TypeError", message });
  }
});

test("null is a setting that is not set", () => {
  app.config({ rateLimit: null, jwtAuth: undefined });
  assert.deepEqual(app.getServiceApp()._app.configuration, { rate_limit: null });
});

test("null is refused for a setting that the core requires", () => {
  const rejects = (config, message) => assert.throws(() => app.config(config), { name: "TypeError", message });
  rejects({ host: null }, 'server setting "host" must be a string');
  rejects(
    { openapi: { securitySchemes: { example: null } } },
    'server setting "openapi.securitySchemes.example" must be an object',
  );
  rejects({ compression: { gzip: null } }, 'server setting "compression.gzip" must be a boolean');
});

test("run and intoRouter reach the native app", async () => {
  await app.run();
  await app.intoRouter();
});
