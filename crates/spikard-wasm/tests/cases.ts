import assert from "node:assert/strict";

export type SpikardWasm = typeof import("@spikard/node-wasm");
export type Case = (wasm: SpikardWasm) => void;

/** Methods that decide or convert something, unlike accessors and copies. */
const BEHAVIOUR = /^(?:is|validate|parse|to[A-Z]|from[A-Z])/u;

/** Every exported name, plus `Class.method` for each validator and codec of an exported class. */
export function exportedSurface(wasm: SpikardWasm): string[] {
  const names: string[] = [];
  for (const [name, value] of Object.entries(wasm)) {
    if (name === "default" || name.startsWith("__")) {
      continue;
    }
    names.push(name);
    const prototype: unknown = typeof value === "function" ? value.prototype : undefined;
    if (typeof prototype === "object" && prototype !== null) {
      names.push(
        ...Object.getOwnPropertyNames(prototype)
          .filter((method) => BEHAVIOUR.test(method))
          .map((method) => `${name}.${method}`),
      );
    }
  }
  return names.toSorted();
}

/** The host cannot construct these classes, so an instance made with `new` owns no Rust value. */
const notConstructible =
  (name: "WasmHandlerResult" | "WasmHookRegistry" | "WasmRequestData"): Case =>
  (wasm) => {
    const type = wasm[name] as unknown as new () => { copyForTransfer(): unknown };
    assert.throws(() => new type().copyForTransfer());
  };

const problem = (wasm: SpikardWasm) =>
  new wasm.WasmProblemDetails(
    "https://example.com/errors/quota",
    "Quota exceeded",
    429,
    "quota_exceeded",
    [new wasm.WasmProblemFieldError("quota", ["body"], "The quota is used up")],
    { limit: 5 },
    "Five requests are allowed",
    "/orders/1",
  );

const PROBLEM_JSON = {
  type: "https://example.com/errors/quota",
  title: "Quota exceeded",
  status: 429,
  detail: "Five requests are allowed",
  instance: "/orders/1",
  code: "quota_exceeded",
  errors: [{ type: "quota", loc: ["body"], msg: "The quota is used up" }],
  limit: 5,
};

/** One case for each entry of `exportedSurface`. */
export const cases: Record<string, Case> = {
  WasmApiKeyConfig: (wasm) => {
    const config = new wasm.WasmApiKeyConfig(["a", "b"], "X-Key");
    const copy = config.copyForTransfer();
    copy.keys = ["c"];
    assert.deepEqual(config.keys, ["a", "b"]);
    assert.equal(config.headerName, "X-Key");
    assert.equal(config.queryParameter, undefined);
    assert.deepEqual(copy.keys, ["c"]);
  },
  WasmAsyncApiConfig: (wasm) => {
    const spec = { asyncapi: "3.0.0" };
    const config = new wasm.WasmAsyncApiConfig(true, spec);
    assert.equal(config.enabled, true);
    assert.deepEqual(config.spec, spec);
  },
  WasmAuthorizationConfig: (wasm) => {
    const config = new wasm.WasmAuthorizationConfig(["admin"], ["read"], ["orders:write"], true);
    assert.deepEqual(config.requiredRoles, ["admin"]);
    assert.deepEqual(config.requiredScopes, ["read"]);
    assert.deepEqual(config.requiredPermissions, ["orders:write"]);
    assert.equal(config.requireAll, true);
  },
  WasmCompressionConfig: (wasm) => {
    const config = new wasm.WasmCompressionConfig(false, true, 2048, 4);
    assert.equal(config.gzip, false);
    assert.equal(config.brotli, true);
    assert.equal(config.minSize, 2048);
    assert.equal(config.quality, 4);
  },
  WasmContactInfo: (wasm) => {
    const contact = new wasm.WasmContactInfo("API team", "api@example.com");
    assert.equal(contact.name, "API team");
    assert.equal(contact.email, "api@example.com");
    assert.equal(contact.url, undefined);
  },
  WasmCorsConfig: (wasm) => {
    const config = new wasm.WasmCorsConfig(
      ["https://example.com"],
      ["GET", "POST"],
      ["content-type", "x-id"],
      ["x-total"],
      600,
      true,
    );
    assert.deepEqual(config.allowedOrigins, ["https://example.com"]);
    assert.equal(config.allowedMethodsJoined(), "GET, POST");
    assert.equal(config.allowedHeadersJoined(), "content-type, x-id");
    assert.deepEqual(config.exposeHeaders, ["x-total"]);
    assert.equal(config.maxAge, 600);
    assert.equal(config.allowCredentials, true);
  },
  "WasmCorsConfig.isMethodAllowed": (wasm) => {
    const config = new wasm.WasmCorsConfig(["https://example.com"], ["GET"]);
    assert.equal(config.isMethodAllowed("get"), true);
    assert.equal(config.isMethodAllowed("DELETE"), false);
  },
  "WasmCorsConfig.isOriginAllowed": (wasm) => {
    const config = new wasm.WasmCorsConfig(["https://example.com"], ["GET"]);
    assert.equal(config.isOriginAllowed("https://example.com"), true);
    assert.equal(config.isOriginAllowed("https://example.org"), false);
    assert.equal(config.isOriginAllowed(""), false);
  },
  WasmHandlerResult: notConstructible("WasmHandlerResult"),
  WasmHookRegistry: notConstructible("WasmHookRegistry"),
  WasmJsonRpcConfig: (wasm) => {
    const config = new wasm.WasmJsonRpcConfig(true, "/api/rpc", false, 10);
    assert.equal(config.enabled, true);
    assert.equal(config.endpointPath, "/api/rpc");
    assert.equal(config.enableBatch, false);
    assert.equal(config.maxBatchSize, 10);
  },
  WasmJsonRpcMethodInfo: (wasm) => {
    const params = { type: "object" };
    const info = new wasm.WasmJsonRpcMethodInfo("orders.list", true, ["orders"], "List orders", params);
    assert.equal(info.methodName, "orders.list");
    assert.equal(info.deprecated, true);
    assert.deepEqual(info.tags, ["orders"]);
    assert.equal(info.description, "List orders");
    assert.deepEqual(info.paramsSchema, params);
    assert.equal(info.resultSchema, undefined);
  },
  WasmJwtAlgorithm: (wasm) => {
    assert.equal(wasm.WasmJwtAlgorithm.Hs256, 0);
    assert.equal(wasm.WasmJwtAlgorithm.Rs256, 3);
  },
  WasmJwtConfig: (wasm) => {
    const config = new wasm.WasmJwtConfig();
    config.leewaySecs = 5n;
    config.audience = ["api"];
    config.issuer = "issuer";
    assert.equal(config.leewaySecs, 5n);
    assert.deepEqual(config.audience, ["api"]);
    assert.equal(config.issuer, "issuer");
    assert.equal(config.key, undefined);
  },
  WasmJwtKeySource: (wasm) => {
    const key = new wasm.WasmJwtKeySource();
    key.type = "public_key_pem";
    key.pem = "public-key";
    assert.equal(key.type, "public_key_pem");
    assert.equal(key.pem, "public-key");
    assert.equal(key.url, undefined);
  },
  WasmLicenseInfo: (wasm) => {
    const license = new wasm.WasmLicenseInfo("MIT", "https://example.com/license");
    assert.equal(license.name, "MIT");
    assert.equal(license.url, "https://example.com/license");
  },
  WasmLifecycleHookPhase: (wasm) => {
    assert.equal(wasm.WasmLifecycleHookPhase.OnRequest, 0);
    assert.equal(wasm.WasmLifecycleHookPhase.OnError, 4);
  },
  WasmLifecycleHookRef: (wasm) => {
    const hook = new wasm.WasmLifecycleHookRef("audit", "auditHandler", ["db"], { level: "info" }, 2);
    assert.equal(hook.name, "audit");
    assert.equal(hook.handler, "auditHandler");
    assert.deepEqual(hook.dependencies, ["db"]);
    assert.deepEqual(hook.config, { level: "info" });
    assert.equal(hook.order, 2);
  },
  WasmLifecycleHooksConfig: (wasm) => {
    const hook = new wasm.WasmLifecycleHookRef("audit", "auditHandler");
    const config = new wasm.WasmLifecycleHooksConfig([hook]);
    assert.deepEqual(
      config.onRequest.map((entry) => entry.name),
      ["audit"],
    );
    assert.equal(config.onError.length, 0);
  },
  WasmMethod: (wasm) => {
    assert.equal(wasm.WasmMethod.Get, 0);
    assert.equal(wasm.WasmMethod.Trace, 8);
  },
  WasmMultipartConfig: (wasm) => {
    const config = new wasm.WasmMultipartConfig(10, 1024n, 512n, 64);
    assert.equal(config.maxParts, 10);
    assert.equal(config.maxPartSize, 1024n);
    assert.equal(config.maxFieldSize, 512n);
    assert.equal(config.maxFilenameLength, 64);
  },
  WasmOpenApiConfig: (wasm) => {
    const config = new wasm.WasmOpenApiConfig(
      true,
      "Orders",
      "2.0.0",
      "/docs",
      "/redoc",
      "/openapi.json",
      [new wasm.WasmServerInfo("https://api.example.com")],
      undefined,
      "Order service",
      new wasm.WasmContactInfo("API team"),
      new wasm.WasmLicenseInfo("MIT"),
    );
    assert.equal(config.title, "Orders");
    assert.equal(config.version, "2.0.0");
    assert.equal(config.openapiJsonPath, "/openapi.json");
    assert.equal(config.servers[0]?.url, "https://api.example.com");
    assert.equal(config.contact?.name, "API team");
    config.clearLicense();
    assert.equal(config.license, undefined);
  },
  WasmParseRequest: (wasm) => {
    const spec = { asyncapi: "3.0.0" };
    assert.deepEqual(new wasm.WasmParseRequest(spec).spec, spec);
  },
  WasmParseResult: (wasm) => {
    const result = new wasm.WasmParseResult(
      "3.0.0",
      "Chat",
      "1.2.0",
      [new wasm.WasmParsedChannel("chat", "/chat", ["message"])],
      [new wasm.WasmParsedOperation("send", "send", "chat")],
      [new wasm.WasmParsedMessage("message")],
    );
    assert.equal(result.specVersion, "3.0.0");
    assert.equal(result.title, "Chat");
    assert.equal(result.apiVersion, "1.2.0");
    assert.equal(result.channels[0]?.address, "/chat");
    assert.equal(result.operations[0]?.action, "send");
    assert.equal(result.messages[0]?.name, "message");
  },
  WasmParsedChannel: (wasm) => {
    const channel = new wasm.WasmParsedChannel("chat", "/chat", ["message"], { ws: {} });
    assert.equal(channel.name, "chat");
    assert.equal(channel.address, "/chat");
    assert.deepEqual(channel.messages, ["message"]);
    assert.deepEqual(channel.bindings, { ws: {} });
  },
  WasmParsedMessage: (wasm) => {
    const message = new wasm.WasmParsedMessage("message", { type: "string" });
    assert.equal(message.name, "message");
    assert.deepEqual(message.schema, { type: "string" });
  },
  WasmParsedOperation: (wasm) => {
    const operation = new wasm.WasmParsedOperation("send", "receive", "chat");
    assert.equal(operation.name, "send");
    assert.equal(operation.action, "receive");
    assert.equal(operation.channel, "chat");
  },
  WasmProblemDetails: (wasm) => {
    const statuses = [
      wasm.WasmProblemDetails.badRequest("reason"),
      wasm.WasmProblemDetails.notFound("reason"),
      wasm.WasmProblemDetails.methodNotAllowed("reason"),
      wasm.WasmProblemDetails.internalServerError("reason"),
    ].map((details) => [details.status, details.detail]);
    assert.deepEqual(statuses, [
      [400, "reason"],
      [404, "reason"],
      [405, "reason"],
      [500, "reason"],
    ]);
    const original = problem(wasm);
    const changed = original.withDetail("other").withInstance("/orders/2");
    assert.equal(changed.detail, "other");
    assert.equal(changed.instance, "/orders/2");
    assert.equal(original.detail, "Five requests are allowed");
  },
  "WasmProblemDetails.toJson": (wasm) => {
    assert.deepEqual(JSON.parse(problem(wasm).toJson()), PROBLEM_JSON);
  },
  "WasmProblemDetails.toJsonPretty": (wasm) => {
    const json = problem(wasm).toJsonPretty();
    assert.ok(json.includes("\n"));
    assert.deepEqual(JSON.parse(json), PROBLEM_JSON);
  },
  WasmProblemFieldError: (wasm) => {
    const error = new wasm.WasmProblemFieldError("missing", ["body", "name"], "Field required");
    assert.equal(error.errorType, "missing");
    assert.deepEqual(error.loc, ["body", "name"]);
    assert.equal(error.msg, "Field required");
    assert.equal(error.input, undefined);
  },
  WasmRateLimitConfig: (wasm) => {
    const config = new wasm.WasmRateLimitConfig(50, 2000n);
    config.burst = 75;
    config.maxKeys = 10;
    assert.equal(config.requests, 50);
    assert.equal(config.periodMs, 2000n);
    assert.equal(config.burst, 75);
    assert.equal(config.maxKeys, 10);
    assert.throws(() => new wasm.WasmRateLimitConfig(50, 2000 as unknown as bigint), TypeError);
  },
  WasmRateLimitKey: (wasm) => {
    assert.equal(wasm.WasmRateLimitKey.ClientAddress, 0);
    assert.equal(wasm.WasmRateLimitKey.Global, 1);
  },
  WasmRequestData: notConstructible("WasmRequestData"),
  WasmRequestIdConfig: (wasm) => {
    assert.equal(new wasm.WasmRequestIdConfig(true).enabled, true);
    assert.equal(new wasm.WasmRequestIdConfig(false).enabled, false);
  },
  WasmResponse: (wasm) => {
    const response = new wasm.WasmResponse(201, { "x-id": "1" }, { id: 1 });
    assert.equal(response.statusCode, 201);
    assert.deepEqual(response.headers, { "x-id": "1" });
    assert.deepEqual(response.content, { id: 1 });

    response.setHeader("x-kind", "response");
    response.setCookie("session", "abc", true, true, 60n, undefined, "/", "Lax");
    assert.deepEqual(response.headers, {
      "x-id": "1",
      "x-kind": "response",
      "set-cookie": "session=abc; Max-Age=60; Path=/; Secure; HttpOnly; SameSite=Lax",
    });
    assert.deepEqual(response.content, { id: 1 });
    assert.equal(response.statusCode, 201);
  },
  WasmSecuritySchemeInfo: (wasm) => {
    const scheme = new wasm.WasmSecuritySchemeInfo();
    scheme.type = "http";
    scheme.scheme = "bearer";
    scheme.bearerFormat = "JWT";
    assert.equal(scheme.type, "http");
    assert.equal(scheme.scheme, "bearer");
    assert.equal(scheme.bearerFormat, "JWT");
    assert.equal(scheme.location, undefined);
  },
  WasmServerConfig: (wasm) => {
    const config = new wasm.WasmServerConfig("0.0.0.0", 9000, 2);
    assert.equal(config.host, "0.0.0.0");
    assert.equal(config.port, 9000);
    assert.equal(config.workers, 2);
    config.compression = new wasm.WasmCompressionConfig(true, false, 512, 3);
    assert.equal(config.compression?.minSize, 512);
    config.clearCompression();
    assert.equal(config.compression, undefined);
    assert.throws(() => {
      config.compression = { gzip: true } as unknown as InstanceType<SpikardWasm["WasmCompressionConfig"]>;
    });
  },
  WasmServerInfo: (wasm) => {
    const server = new wasm.WasmServerInfo("https://api.example.com", "Production");
    assert.equal(server.url, "https://api.example.com");
    assert.equal(server.description, "Production");
  },
  WasmToolInfo: (wasm) => {
    const tool = new wasm.WasmToolInfo("orders_list", "List orders");
    tool.readOnly = true;
    assert.equal(tool.name, "orders_list");
    assert.equal(tool.description, "List orders");
    assert.equal(tool.readOnly, true);
    assert.equal(tool.destructive, undefined);
  },
  WasmValidateRequest: (wasm) => {
    const request = new wasm.WasmValidateRequest({ asyncapi: "3.0.0" }, "chat", "message", { text: "hi" });
    assert.deepEqual(request.spec, { asyncapi: "3.0.0" });
    assert.equal(request.channel, "chat");
    assert.equal(request.message, "message");
    assert.deepEqual(request.payload, { text: "hi" });
  },
  WasmValidationResponse: (wasm) => {
    const response = new wasm.WasmValidationResponse(false, ["text is required"]);
    assert.equal(response.valid, false);
    assert.deepEqual(response.errors, ["text is required"]);
  },
};

/** Fail when an export has no case, or when a case names something the package does not export. */
export function assertEveryExportHasACase(wasm: SpikardWasm): void {
  assert.deepEqual(exportedSurface(wasm), Object.keys(cases).toSorted());
}

/** The package has no server, so it must not offer a request dispatcher (ADR 0026). */
export function assertNoRequestDispatcher(wasm: SpikardWasm): void {
  assert.deepEqual(
    Object.keys(wasm).filter((name) => /handle_?request|set_?router/iu.test(name)),
    [],
  );
}
