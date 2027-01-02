/**
 * Typed-handler `App` for spikard (CommonJS).
 *
 * A route takes zod schemas for the request body, the query string and the path parameters. Each
 * schema is converted to JSON Schema, so the Rust core rejects invalid requests with a 422 problem
 * response. The zod schema then parses the accepted value, which applies what JSON Schema cannot
 * express, for example `.refine()` and `.transform()`; a failure there is a 422 as well.
 *
 * The low-level service `App`, which registers raw handlers, is `require('@spikard/node/service').App`.
 */

// Read the low-level primitives from their source modules, not from `entry.cjs`, which exports the
// `App` below. They load lazily, and `service.cjs` before `index.js`, to avoid load-time cycles.
let _cachedBindings = null;

function getBindings() {
  if (_cachedBindings === null) {
    const service = require("./service.cjs");
    const native = require("./index");
    _cachedBindings = { App: service.App, Method: native.Method, RouteBuilder: native.RouteBuilder };
  }
  return _cachedBindings;
}

// zod v4 exports `toJSONSchema`; zod 3.25 has the v4 API under the `zod/v4` subpath.
function resolveZodToJsonSchema() {
  const zod = require("zod");
  if (typeof zod.toJSONSchema === "function") return zod.toJSONSchema;
  try {
    const v4 = require("zod/v4");
    if (typeof v4.toJSONSchema === "function") return v4.toJSONSchema;
  } catch (_error) {
    // No zod/v4 subpath: report the version requirement below.
  }
  throw new Error("spikard: App requires zod >= 3.25 (with toJSONSchema)");
}
const zodToJsonSchema = resolveZodToJsonSchema();

// `input`: the core validates the request before zod applies defaults and transforms.
// `any`: a type without a JSON Schema equivalent is left to the zod parse.
const toJsonSchema = (schema) => zodToJsonSchema(schema, { io: "input", unrepresentable: "any" });

const PROBLEM_CONTENT_TYPE = "application/problem+json";
const PROBLEM_TYPE_BASE = "https://goldziher.github.io/spikard/errors";

// The names and types of every setting that a route option or `config` takes, as `index.d.ts` declares
// them. The native module and the core drop most names they do not know, and a dropped name can be the
// one that protects a route. `tests/app.test.mjs` compares these shapes with `index.d.ts`.
//
// A shape is the name of a leaf type, `{ list }`, `{ record }`, `{ fields }` or, for a union that the
// property `type` tells apart, `{ variants }`. `nullable` names the fields that the core declares as
// optional. Only those take `null`.
const STRING = "string";
const BOOLEAN = "boolean";
const INTEGER = "integer";
const ANY = "any";
const list = (item) => ({ list: item });
const record = (item) => ({ record: item });
const object = (fields, nullable = []) => ({ fields, nullable });
const variants = (byType, nullable = []) => ({
  variants: Object.fromEntries(
    Object.entries(byType).map(([type, fields]) => [type, object({ type: STRING, ...fields }, nullable)]),
  ),
});
const STRINGS = list(STRING);

const COMPRESSION = object({ gzip: BOOLEAN, brotli: BOOLEAN, minSize: INTEGER, quality: INTEGER });
const RATE_LIMIT = object(
  { requests: INTEGER, periodMs: INTEGER, burst: INTEGER, key: STRING, maxKeys: INTEGER, ipv6PrefixLength: INTEGER },
  ["burst", "maxKeys", "ipv6PrefixLength"],
);
const JWT = object(
  {
    algorithm: STRING,
    key: variants(
      {
        secret: { secret: STRING },
        public_key_pem: { pem: STRING },
        jwks: { url: STRING, cacheTtlMs: INTEGER, minRefreshIntervalMs: INTEGER },
      },
      ["cacheTtlMs", "minRefreshIntervalMs"],
    ),
    audience: STRINGS,
    issuer: STRING,
    leewaySecs: INTEGER,
  },
  ["key", "issuer"],
);
const API_KEY = object({ keys: STRINGS, headerName: STRING, queryParameter: STRING }, ["headerName", "queryParameter"]);
const HOOKS = list(object({ name: STRING, handler: STRING, dependencies: STRINGS, config: ANY, order: INTEGER }));

/** The shape of each key of the `middleware` route option. Each is the `RouteBuilder` method of the same name. */
const MIDDLEWARE_SHAPES = {
  cors: object({
    allowedOrigins: STRINGS,
    allowedMethods: STRINGS,
    allowedHeaders: STRINGS,
    exposeHeaders: STRINGS,
    maxAge: INTEGER,
    allowCredentials: BOOLEAN,
  }),
  compression: COMPRESSION,
  bodyLimit: INTEGER,
  requestTimeout: INTEGER,
  rateLimit: RATE_LIMIT,
  requestId: BOOLEAN,
  jwtAuth: JWT,
  apiKeyAuth: API_KEY,
  authorization: object({
    requiredRoles: STRINGS,
    requiredScopes: STRINGS,
    requiredPermissions: STRINGS,
    requireAll: BOOLEAN,
  }),
  lifecycleHooks: object({
    onRequest: HOOKS,
    preValidation: HOOKS,
    preHandler: HOOKS,
    onResponse: HOOKS,
    onError: HOOKS,
  }),
  openrpcSpec: ANY,
};

/** The shape of `ServerConfig`. */
const SERVER_CONFIG_SHAPE = object(
  {
    host: STRING,
    port: INTEGER,
    workers: INTEGER,
    enableRequestId: BOOLEAN,
    maxBodySize: INTEGER,
    headerReadTimeoutMs: INTEGER,
    responseHeadersTimeoutMs: INTEGER,
    streamIdleTimeoutMs: INTEGER,
    maxConnections: INTEGER,
    multipart: object({ maxParts: INTEGER, maxPartSize: INTEGER, maxFieldSize: INTEGER, maxFilenameLength: INTEGER }, [
      "maxParts",
      "maxPartSize",
      "maxFieldSize",
      "maxFilenameLength",
    ]),
    compression: COMPRESSION,
    rateLimit: RATE_LIMIT,
    trustedProxies: STRINGS,
    jwtAuth: JWT,
    apiKeyAuth: API_KEY,
    publicRoutes: STRINGS,
    staticFiles: list(
      object(
        {
          directory: STRING,
          routePrefix: STRING,
          indexFile: BOOLEAN,
          cacheControl: STRING,
          allowWellKnown: BOOLEAN,
          allowExternalSymlinks: BOOLEAN,
        },
        ["cacheControl"],
      ),
    ),
    shutdownTimeoutMs: INTEGER,
    stopAcceptWindowMs: INTEGER,
    handleSignals: BOOLEAN,
    asyncapi: object({ enabled: BOOLEAN, spec: ANY, enableDevEndpoints: BOOLEAN }, ["spec"]),
    openapi: object(
      {
        enabled: BOOLEAN,
        title: STRING,
        version: STRING,
        description: STRING,
        swaggerUiPath: STRING,
        redocPath: STRING,
        openapiJsonPath: STRING,
        contact: object({ name: STRING, email: STRING, url: STRING }, ["name", "email", "url"]),
        license: object({ name: STRING, url: STRING }, ["url"]),
        servers: list(object({ url: STRING, description: STRING }, ["description"])),
        securitySchemes: record(
          variants(
            {
              http: { scheme: STRING, bearerFormat: STRING },
              // `in` is the name that the core and OpenAPI use for `location`.
              apiKey: { location: STRING, in: STRING, name: STRING },
            },
            ["bearerFormat"],
          ),
        ),
      },
      ["description", "contact", "license"],
    ),
    jsonrpc: object({ enabled: BOOLEAN, endpointPath: STRING, enableBatch: BOOLEAN, maxBatchSize: INTEGER }),
    backgroundTasks: object({
      enabled: BOOLEAN,
      maxQueueSize: INTEGER,
      maxConcurrentTasks: INTEGER,
      drainTimeoutSecs: INTEGER,
    }),
    health: object({ livenessPath: STRING, readinessPath: STRING, checkTimeoutMs: INTEGER }, ["checkTimeoutMs"]),
    recordedHeaders: STRINGS,
    exposeErrorDetails: BOOLEAN,
    development: BOOLEAN,
    responseValidation: STRING,
    securityHeaders: object(
      {
        hsts: object({ maxAgeSecs: INTEGER, includeSubdomains: BOOLEAN, preload: BOOLEAN }),
        frameOptions: STRING,
        frameAncestors: STRINGS,
        referrerPolicy: STRING,
      },
      ["hsts", "frameOptions", "referrerPolicy"],
    ),
    websocket: object(
      {
        maxFrameSize: INTEGER,
        maxMessageSize: INTEGER,
        sendBuffer: INTEGER,
        pingIntervalMs: INTEGER,
        maxConnections: INTEGER,
        allowedOrigins: STRINGS,
        subprotocols: STRINGS,
      },
      ["maxFrameSize", "maxMessageSize", "sendBuffer", "pingIntervalMs", "maxConnections", "allowedOrigins"],
    ),
    sse: object({ keepAliveMs: INTEGER, keepAliveText: STRING, buffer: INTEGER, maxConnections: INTEGER }, [
      "keepAliveMs",
      "keepAliveText",
      "buffer",
      "maxConnections",
    ]),
  },
  [
    "maxBodySize",
    "headerReadTimeoutMs",
    "responseHeadersTimeoutMs",
    "streamIdleTimeoutMs",
    "maxConnections",
    "compression",
    "rateLimit",
    "jwtAuth",
    "apiKeyAuth",
    "shutdownTimeoutMs",
    "stopAcceptWindowMs",
    "asyncapi",
    "openapi",
    "jsonrpc",
    "health",
  ],
);

/** Route options that hold a zod schema. */
const SCHEMA_OPTIONS = ["body", "query", "params"];

/** The keys of the `middleware` route option. */
const MIDDLEWARE_OPTIONS = Object.keys(MIDDLEWARE_SHAPES);

const ROUTE_OPTIONS = new Set([...SCHEMA_OPTIONS, "middleware"]);

const isObject = (value) => value !== null && typeof value === "object" && !Array.isArray(value);

const LEAF_TYPES = {
  string: ["a string", (value) => typeof value === "string"],
  boolean: ["a boolean", (value) => typeof value === "boolean"],
  integer: ["a non-negative integer", (value) => Number.isSafeInteger(value) && value >= 0],
  any: ["a value", () => true],
};

/**
 * Throw a `TypeError` for a name that `shape` does not have, or a value of another type. A message
 * names the setting and never shows its value, which can be a secret.
 *
 * `context` says whose settings these are. A nested `null` passes when `nullable` is true and the
 * field is one of the shape's `nullable` names.
 */
function checkShape(value, shape, path, context) {
  const reject = (expected) => {
    throw new TypeError(`${context.prefix}${context.kind} "${path}" must be ${expected}`);
  };
  if (typeof shape === "string") {
    const [expected, accepts] = LEAF_TYPES[shape];
    if (!accepts(value)) reject(expected);
    return;
  }
  const child = (entry, entryShape, name, nullable = false) => {
    if (entry === undefined || (entry === null && context.nullable && nullable)) return;
    checkShape(entry, entryShape, name, context);
  };
  if (shape.list !== undefined) {
    if (!Array.isArray(value)) reject("an array");
    value.forEach((entry, index) => checkShape(entry, shape.list, `${path}[${index}]`, context));
    return;
  }
  if (!isObject(value)) reject("an object");
  if (shape.record !== undefined) {
    for (const [name, entry] of Object.entries(value)) child(entry, shape.record, `${path}.${name}`);
    return;
  }
  let { fields, nullable } = shape;
  if (shape.variants !== undefined) {
    if (!Object.hasOwn(shape.variants, value.type)) {
      const types = Object.keys(shape.variants).join(", ");
      throw new TypeError(`${context.prefix}${context.kind} "${path}.type" must be one of: ${types}`);
    }
    ({ fields, nullable } = shape.variants[value.type]);
  }
  for (const [name, entry] of Object.entries(value)) {
    const nested = path === "" ? name : `${path}.${name}`;
    if (!Object.hasOwn(fields, name)) {
      throw new TypeError(`${context.prefix}unknown ${context.kind}s: ${nested}`);
    }
    child(entry, fields[name], nested, nullable.includes(name));
  }
}

/** Check the options of a route before any of them reaches `RouteBuilder`. */
function checkRouteOptions(method, path, options) {
  const prefix = `${method} ${path}: `;
  if (!isObject(options)) {
    throw new TypeError(`${prefix}the route options must be an object`);
  }
  // A misspelled option must not pass silently: it could be the one that protects the route.
  const unknown = Object.keys(options).filter((option) => !ROUTE_OPTIONS.has(option));
  if (unknown.length > 0) {
    const hint = unknown.some((option) => MIDDLEWARE_OPTIONS.includes(option))
      ? '; middleware settings go in "middleware"'
      : "";
    throw new TypeError(`${prefix}unknown route options: ${unknown.join(", ")}${hint}`);
  }
  for (const [name, value] of Object.entries(options)) {
    if (value === undefined) continue;
    if (SCHEMA_OPTIONS.includes(name)) {
      if (typeof value?.safeParse !== "function") {
        throw new TypeError(`${prefix}route option "${name}" must be a zod schema`);
      }
      continue;
    }
    // The native module rejects a nested `null`, so it is a wrong type here.
    checkShape(value, object(MIDDLEWARE_SHAPES), name, { prefix, kind: "route option", nullable: false });
  }
}

/** Check a `ServerConfig`. The core reads `null` as a setting that is not set. */
function checkServerConfig(config) {
  if (!isObject(config)) {
    throw new TypeError("the server configuration must be an object");
  }
  checkShape(config, SERVER_CONFIG_SHAPE, "", { prefix: "", kind: "server setting", nullable: true });
}

/** The methods whose routes can declare a request body. */
const BODY_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"]);

/** The `source` of a property in the core's parameter schema. */
const PARAMETER_SOURCES = { query: "query", params: "path" };

const isPromiseLike = (value) => value !== null && typeof value === "object" && typeof value.then === "function";

const problem = (status, slug, title, extensions) => ({
  status_code: status,
  content: { type: `${PROBLEM_TYPE_BASE}/${slug}`, title, status, code: slug.replaceAll("-", "_"), ...extensions },
  headers: { "content-type": PROBLEM_CONTENT_TYPE },
});

const validationProblem = (errors) =>
  problem(422, "validation-error", "Request Validation Failed", {
    detail: `${errors.length} validation error${errors.length === 1 ? "" : "s"} in request`,
    errors,
  });

const internalErrorProblem = (error) => {
  // The response must not reveal the exception, so the log is the only place that shows it.
  console.error("Handler error:", error);
  return problem(500, "internal-server-error", "Internal Server Error", {
    detail: "The server failed to process the request",
  });
};

/** Map a handler's return value onto the wire form of `spikard::Response`. */
const toEnvelope = (response) => ({
  status_code: response.statusCode ?? 200,
  content: response.content,
  headers: response.headers ?? {},
});

const methodValue = (name) => {
  const { Method } = getBindings();
  const methods = {
    GET: Method.Get,
    POST: Method.Post,
    PUT: Method.Put,
    PATCH: Method.Patch,
    DELETE: Method.Delete,
    HEAD: Method.Head,
    OPTIONS: Method.Options,
    CONNECT: Method.Connect,
    TRACE: Method.Trace,
  };
  const method = methods[name.toUpperCase()];
  if (method === undefined) {
    throw new Error(`Unknown HTTP method: ${name}`);
  }
  return method;
};

/**
 * Combine the `query` and `params` schemas into the one schema the core takes, where every property
 * names its source. Returns `null` when the route has neither.
 *
 * A schema without known properties, such as `z.record()`, still counts: the core only passes on the
 * undecoded query (`raw_query_params`) of a route that has a parameter schema.
 */
function parameterSchema(options) {
  if (options.query === undefined && options.params === undefined) return null;
  const properties = {};
  const required = [];
  for (const [option, source] of Object.entries(PARAMETER_SOURCES)) {
    if (options[option] === undefined) continue;
    const schema = toJsonSchema(options[option]);
    for (const [name, property] of Object.entries(schema.properties ?? {})) {
      if (Object.hasOwn(properties, name)) {
        throw new Error(`Parameter "${name}" is in both the query and the params schema`);
      }
      properties[name] = { ...property, source };
    }
    required.push(...(schema.required ?? []));
  }
  return { type: "object", properties, required };
}

/** The query as strings; a key that occurs more than once becomes an array. */
const rawQuery = (request) =>
  Object.fromEntries(
    Object.entries(request.raw_query_params ?? {}).map(([name, values]) => [
      name,
      values.length === 1 ? values[0] : values,
    ]),
  );

/** `raw`, with the values the core has already converted to the types of the schema. */
const withConverted = (raw, converted, names) => ({
  ...raw,
  ...Object.fromEntries(names.filter((name) => Object.hasOwn(converted, name)).map((name) => [name, converted[name]])),
});

/** Run a zod schema, asynchronously only when it has an async refinement or transform. */
function parse(schema, value) {
  try {
    return schema.safeParse(value);
  } catch (_error) {
    // zod throws from `safeParse` on an async check; any other error is thrown again here.
    return schema.safeParseAsync(value);
  }
}

/** Build the function that turns a raw request into a typed one, or into validation errors. */
function requestParser(options, coreSchema) {
  const schemas = SCHEMA_OPTIONS.filter((option) => options[option] !== undefined);
  const names = (option) =>
    Object.entries(coreSchema?.properties ?? {})
      .filter(([, property]) => property.source === PARAMETER_SOURCES[option])
      .map(([name]) => name);
  const queryNames = names("query");
  const pathNames = names("params");

  const inputs = (request) => {
    const converted = request.validated_params ?? {};
    return {
      body: request.body,
      query:
        options.query === undefined
          ? (request.query_params ?? {})
          : withConverted(rawQuery(request), converted, queryNames),
      params:
        options.params === undefined
          ? (request.path_params ?? {})
          : withConverted(request.path_params ?? {}, converted, pathNames),
    };
  };

  const collect = (values, results) => {
    const errors = [];
    schemas.forEach((option, index) => {
      const result = results[index];
      if (result.success) {
        values[option] = result.data;
        return;
      }
      const source = PARAMETER_SOURCES[option] ?? option;
      for (const issue of result.error.issues) {
        errors.push({ type: issue.code, loc: [source, ...issue.path.map(String)], msg: issue.message });
      }
    });
    return { values, errors };
  };

  return (request) => {
    const values = inputs(request);
    const results = schemas.map((option) => parse(options[option], values[option]));
    return results.some(isPromiseLike)
      ? Promise.all(results).then((settled) => collect(values, settled))
      : collect(values, results);
  };
}

function applyMiddleware(builder, middleware = {}) {
  let result = builder;
  for (const option of MIDDLEWARE_OPTIONS) {
    if (middleware[option] !== undefined) {
      result = result[option](middleware[option]);
    }
  }
  return result;
}

const toSnakeCase = (name) => name.replace(/[A-Z]/g, (letter) => `_${letter.toLowerCase()}`);

/** The wire form of a security scheme keeps its names, except that `location` is `in`. */
const securitySchemeToWire = ({ location, ...scheme }) =>
  location === undefined ? scheme : { ...scheme, in: location };

/** Convert a `ServerConfig` to the form the core reads. The core rejects a key that it does not know. */
function configToWire(value) {
  if (Array.isArray(value)) return value.map(configToWire);
  if (value === null || typeof value !== "object") return value;
  return Object.fromEntries(
    Object.entries(value).map(([key, entry]) => {
      // An AsyncAPI document is data: its keys are not configuration names.
      if (key === "spec") return [key, entry];
      if (key === "securitySchemes" && entry !== null && typeof entry === "object") {
        const schemes = Object.entries(entry).map(([name, scheme]) => [name, securitySchemeToWire(scheme)]);
        return ["security_schemes", Object.fromEntries(schemes)];
      }
      return [toSnakeCase(key), configToWire(entry)];
    }),
  );
}

// The messages of a client that wait for the handler. More of them stay in the socket.
const INBOX_SIZE = 8;

// How long a WebSocket handler can take to settle after its connection is over, in milliseconds. A promise cannot be
// cancelled, so the server stops waiting then, and every later send of the handler fails.
const CLOSE_GRACE = 1000;

const contextOf = (message) => ({
  connectionId: message.id,
  pathParams: message.request.path_params ?? {},
  query: message.request.query_params ?? {},
  headers: message.request.headers ?? {},
  cookies: message.request.cookies ?? {},
  claims: message.request.claims ?? null,
});

const native = () => require("./index");

/** A bounded queue that can be closed, so that nobody waits for a connection that is over. */
function inbox() {
  const items = [];
  const receivers = [];
  const senders = [];
  let closed = false;
  return {
    async put(item) {
      while (!closed && receivers.length === 0 && items.length >= INBOX_SIZE) {
        await new Promise((resolve) => senders.push(resolve));
      }
      if (closed) return;
      const receiver = receivers.shift();
      if (receiver) receiver(item);
      else items.push(item);
    },
    get() {
      if (items.length > 0) {
        senders.shift()?.();
        return Promise.resolve(items.shift());
      }
      if (closed) return Promise.resolve(undefined);
      return new Promise((resolve) => receivers.push(resolve));
    },
    close() {
      closed = true;
      for (const resolve of receivers.splice(0)) resolve(undefined);
      for (const resolve of senders.splice(0)) resolve();
    },
  };
}

/** The connection that a WebSocket handler gets. */
function webSocketConnection(message, queue) {
  const id = message.id;
  const connection = {
    ...contextOf(message),
    protocol: message.protocol ?? undefined,
    closeCode: undefined,
    closeReason: "",
    receive: () => queue.get(),
    async receiveText() {
      const received = await queue.get();
      if (typeof received !== "string")
        throw new Error(
          `expected a text message, got ${received === undefined ? "the end of the connection" : "a binary one"}`,
        );
      return received;
    },
    async receiveJson() {
      return JSON.parse(await connection.receiveText());
    },
    async send(data) {
      if (!(await native().nativeSocketSend(id, data))) {
        throw new Error("the WebSocket is closed");
      }
    },
    sendText: (text) => connection.send(text),
    sendBytes: (bytes) => connection.send(Buffer.from(bytes)),
    sendJson: (value) => connection.send(JSON.stringify(value)),
    close: (code = 1000, reason = "") => native().nativeSocketClose(id, code, reason),
    async *[Symbol.asyncIterator]() {
      for (let received = await queue.get(); received !== undefined; received = await queue.get()) {
        yield received;
      }
    },
  };
  return connection;
}

/** The function that the native side calls for one WebSocket route. It never rejects. */
function webSocketEndpoint(handler) {
  const connections = new Map();

  const serve = async (connection, queue) => {
    try {
      await handler(connection);
      await connection.close();
    } catch (error) {
      console.error("WebSocket handler error:", error);
      await connection.close(1011);
    } finally {
      queue.close();
    }
  };

  return async (_error, message) => {
    if (message.op === "open") {
      const queue = inbox();
      const connection = webSocketConnection(message, queue);
      // Not awaited: the handler runs as long as the connection.
      connections.set(message.id, { connection, queue, done: serve(connection, queue) });
      return {};
    }
    const open = connections.get(message.id);
    if (open === undefined) return {};
    if (message.op === "message") {
      await open.queue.put(message.binary === undefined ? message.text : Buffer.from(message.binary));
      return {};
    }
    connections.delete(message.id);
    open.connection.closeCode = message.code ?? undefined;
    open.connection.closeReason = message.reason ?? "";
    open.queue.close();
    let timer;
    await Promise.race([open.done, new Promise((resolve) => (timer = setTimeout(resolve, CLOSE_GRACE)))]);
    clearTimeout(timer);
    return {};
  };
}

/** The wire form of an event that a handler yields. */
function wireEvent(event) {
  if (event === null || typeof event !== "object" || event.data === undefined) {
    throw new TypeError("an event is an object with a `data` value");
  }
  if (/[\r\n]/.test(event.event ?? "") || /[\r\n\0]/.test(event.id ?? "")) {
    throw new TypeError("an event type or ID must not contain a line break");
  }
  return { data: event.data, event_type: event.event ?? null, id: event.id ?? null, retry: event.retry ?? null };
}

/** The function that the native side calls for one server-sent events route. It never rejects. */
function sseEndpoint(handler, onDisconnect) {
  const connections = new Map();

  return async (_error, message) => {
    try {
      if (message.op === "open") {
        const abort = new AbortController();
        const context = {
          ...contextOf(message),
          lastEventId: message.last_event_id ?? undefined,
          signal: abort.signal,
        };
        const iterator = handler(context)[Symbol.asyncIterator]();
        connections.set(message.id, { iterator, context, abort });
        return {};
      }
      const open = connections.get(message.id);
      if (open === undefined) return {};
      if (message.op === "next") {
        const step = await open.iterator.next();
        return step.done ? {} : { event: wireEvent(step.value) };
      }
      connections.delete(message.id);
      open.abort.abort();
      // A generator runs `return` after its pending step, so it is not awaited here.
      // The executor turns a synchronous throw of `return` into a rejection, so `onDisconnect` still runs.
      new Promise((resolve) => resolve(open.iterator.return?.())).catch((error) =>
        console.error("Handler error:", error),
      );
      await onDisconnect?.(open.context);
    } catch (error) {
      console.error("Server-sent events handler error:", error);
      // An error of `open` refuses the connection.
      if (message.op === "open") throw error;
    }
    return {};
  };
}

/** The client side of a WebSocket connection of a `TestClient`. */
function testWebSocket(socket) {
  const client = {
    closeCode: undefined,
    closeReason: "",
    async receive() {
      const message = await socket.receive();
      if (message.code !== undefined) {
        client.closeCode = message.code;
        client.closeReason = message.reason;
        return undefined;
      }
      return message.text ?? Buffer.from(message.binary);
    },
    async receiveText() {
      const received = await client.receive();
      if (typeof received !== "string")
        throw new Error(
          `expected a text message, got ${received === undefined ? `a close (${client.closeCode})` : "a binary one"}`,
        );
      return received;
    },
    async receiveJson() {
      return JSON.parse(await client.receiveText());
    },
    send: (data) => socket.send(data),
    sendText: (text) => socket.send(text),
    sendBytes: (bytes) => socket.send(Buffer.from(bytes)),
    sendJson: (value) => socket.send(JSON.stringify(value)),
    close: (code = 1000, reason = "") => socket.close(code, reason),
  };
  return client;
}

/** A server of an application on a free local port, and connections to it. */
class TestClient {
  constructor(server) {
    this.server = server;
    this.connections = new Set();
  }

  /** Start the server of `app`. An application can be served once. */
  static async fromApp(app) {
    return new TestClient(await app.startTestServer());
  }

  /** The address of the server, such as `http://127.0.0.1:50000`. */
  get baseUrl() {
    return `http://${this.server.address}`;
  }

  /**
   * Send one HTTP request. `json` is sent as a JSON body, `body` as it is.
   * An error status is a response, not an exception.
   */
  request(method, path, { headers, json, body } = {}) {
    const sent = new Headers(headers);
    if (json !== undefined && !sent.has("content-type")) sent.set("content-type", "application/json");
    return fetch(`${this.baseUrl}${path}`, {
      method,
      headers: sent,
      body: json === undefined ? body : JSON.stringify(json),
      redirect: "manual",
    });
  }

  get(path, options) {
    return this.request("GET", path, options);
  }

  head(path, options) {
    return this.request("HEAD", path, options);
  }

  options(path, options) {
    return this.request("OPTIONS", path, options);
  }

  post(path, options) {
    return this.request("POST", path, options);
  }

  put(path, options) {
    return this.request("PUT", path, options);
  }

  patch(path, options) {
    return this.request("PATCH", path, options);
  }

  delete(path, options) {
    return this.request("DELETE", path, options);
  }

  /** Open a WebSocket to `path`. */
  async websocket(path, headers = {}) {
    const socket = testWebSocket(await this.server.websocket(path, Object.entries(headers)));
    this.connections.add(socket);
    return socket;
  }

  /** The events of `path`. The connection opens at the first step and closes when the iteration ends. */
  sse(path, headers = {}) {
    const { server, connections } = this;
    let opened;
    let closed = false;
    const connection = {
      close: async () => {
        closed = true;
        // A stream that is still opening is not waited for, or the server could not be stopped while the
        // headers are pending. The iteration closes it when it opens.
        await opened?.close();
      },
    };
    connections.add(connection);
    const iterator = (async function* events() {
      if (closed) return;
      try {
        opened = await server.sse(path, Object.entries(headers));
      } catch (error) {
        // The stop of the client ends an open that is pending.
        if (closed) return;
        throw error;
      }
      try {
        if (closed) return;
        for (let event = await opened.next(); event !== null; event = await opened.next()) {
          yield {
            data: event.data,
            event: event.event ?? undefined,
            id: event.id ?? undefined,
            retry: event.retry ?? undefined,
          };
        }
      } finally {
        await connection.close();
      }
    })();
    iterator.close = connection.close;
    return iterator;
  }

  /** Close the connections and stop the server. */
  async close() {
    const results = await Promise.allSettled([...this.connections].map(async (connection) => connection.close()));
    this.connections.clear();
    await this.server.stop();
    const failed = results.find((result) => result.status === "rejected");
    if (failed) throw failed.reason;
  }
}

/** Application that registers routes with typed handlers. */
class App {
  /** `options.config` is the server configuration, checked as `config()` checks it. */
  constructor(options = {}) {
    if (!isObject(options)) {
      throw new TypeError("the application options must be an object");
    }
    const unknown = Object.keys(options).filter((option) => option !== "config");
    if (unknown.length > 0) {
      throw new TypeError(`unknown application options: ${unknown.join(", ")}`);
    }
    this.serviceApp = new (getBindings().App)();
    if (options.config !== undefined) this.config(options.config);
  }

  /** Register a GET route: `get(path, handler)` or `get(path, options, handler)`. */
  get(path, options, handler) {
    return this.route("GET", path, options, handler);
  }

  /** Register a POST route: `post(path, handler)` or `post(path, options, handler)`. */
  post(path, options, handler) {
    return this.route("POST", path, options, handler);
  }

  /** Register a PUT route: `put(path, handler)` or `put(path, options, handler)`. */
  put(path, options, handler) {
    return this.route("PUT", path, options, handler);
  }

  /** Register a PATCH route: `patch(path, handler)` or `patch(path, options, handler)`. */
  patch(path, options, handler) {
    return this.route("PATCH", path, options, handler);
  }

  /** Register a DELETE route: `delete(path, handler)` or `delete(path, options, handler)`. */
  delete(path, options, handler) {
    return this.route("DELETE", path, options, handler);
  }

  /** Register a HEAD route: `head(path, handler)` or `head(path, options, handler)`. */
  head(path, options, handler) {
    return this.route("HEAD", path, options, handler);
  }

  /** Register an OPTIONS route: `options(path, handler)` or `options(path, options, handler)`. */
  options(path, options, handler) {
    return this.route("OPTIONS", path, options, handler);
  }

  /** Register a CONNECT route: `connect(path, handler)` or `connect(path, options, handler)`. */
  connect(path, options, handler) {
    return this.route("CONNECT", path, options, handler);
  }

  /** Register a TRACE route: `trace(path, handler)` or `trace(path, options, handler)`. */
  trace(path, options, handler) {
    return this.route("TRACE", path, options, handler);
  }

  /**
   * Register a route for an HTTP method given by name: `route(method, path, handler)` or
   * `route(method, path, options, handler)`.
   */
  route(method, path, optionsOrHandler, maybeHandler) {
    const [options, handler] =
      typeof optionsOrHandler === "function" ? [{}, optionsOrHandler] : [optionsOrHandler ?? {}, maybeHandler];
    const methodEnum = methodValue(method);
    if (typeof handler !== "function") {
      throw new TypeError(`${method} ${path}: the handler must be a function`);
    }
    checkRouteOptions(method, path, options);
    if (options.body !== undefined && !BODY_METHODS.has(method.toUpperCase())) {
      throw new TypeError(`${method} ${path}: a ${method} route cannot declare a request body`);
    }

    let builder = new (getBindings().RouteBuilder)(methodEnum, path);
    if (options.body !== undefined) {
      builder = builder.requestSchemaJson(toJsonSchema(options.body));
    }
    const coreSchema = parameterSchema(options);
    if (coreSchema !== null) {
      builder = builder.paramsSchemaJson(coreSchema);
    }
    builder = applyMiddleware(builder, options.middleware);

    const parseRequest = requestParser(options, coreSchema);
    const dispatch = (request, { values, errors }) => {
      if (errors.length > 0) {
        return validationProblem(errors);
      }
      const headers = request.headers ?? {};
      const response = handler({
        ...values,
        headers,
        cookies: request.cookies ?? {},
        method: request.method,
        path: request.path,
        contentType: headers["content-type"],
      });
      return isPromiseLike(response) ? response.then(toEnvelope) : toEnvelope(response);
    };

    // The native side calls `(error, request)`. It accepts the envelope itself or a promise for it,
    // so the bridge is not `async`: a synchronous handler answers without a promise.
    this.serviceApp.registerRoute(builder, (_error, request) => {
      try {
        const parsed = parseRequest(request);
        const envelope = isPromiseLike(parsed)
          ? parsed.then((outcome) => dispatch(request, outcome))
          : dispatch(request, parsed);
        return isPromiseLike(envelope) ? envelope.then(undefined, internalErrorProblem) : envelope;
      } catch (error) {
        return internalErrorProblem(error);
      }
    });
    return this;
  }

  /**
   * Register a WebSocket route. The connection is open while the promise of `handler` is pending, and
   * it closes with code 1000 when the promise resolves.
   */
  websocket(path, handler) {
    if (typeof handler !== "function") {
      throw new TypeError(`websocket ${path}: the handler must be a function`);
    }
    this.serviceApp._app.nativeWebsocket(path, webSocketEndpoint(handler));
    return this;
  }

  /**
   * Register a route that sends server-sent events. `handler` is called once for each connection and
   * returns an async iterable of events. When the client disconnects, `stream.signal` aborts, the
   * iterator is returned and `options.onDisconnect` is called.
   */
  sse(path, handler, options = {}) {
    if (typeof handler !== "function") {
      throw new TypeError(`sse ${path}: the handler must be a function`);
    }
    this.serviceApp._app.nativeSse(path, sseEndpoint(handler, options.onDisconnect));
    return this;
  }

  /** Start a server on a free local port, for `TestClient`. */
  startTestServer() {
    return this.serviceApp._app.nativeStartTestServer(this.wireConfig);
  }

  /** Set the server configuration. An unknown setting or an invalid value is a `TypeError`. */
  config(config) {
    checkServerConfig(config);
    const wire = configToWire(config);
    try {
      this.serviceApp.config(wire);
    } catch (error) {
      throw new TypeError(`invalid server configuration: ${error.message}`, { cause: error });
    }
    this.wireConfig = JSON.stringify(wire);
    return this;
  }

  /** Start the HTTP server. The promise settles when the server stops. */
  async run() {
    await this.serviceApp.run();
  }

  /** Check that the configuration and the routes build a router, without starting a server. */
  async intoRouter() {
    await this.serviceApp.into_router();
  }

  /** The low-level service `App` that this one registers its routes with. */
  getServiceApp() {
    return this.serviceApp;
  }
}

module.exports = { App, TestClient };
