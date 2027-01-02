import { App, type CorsConfig, type Method, ProblemCode, problemCodeDetails, serverConfigDefault } from "@spikard/node";
import { Method as ServiceMethod, RouteBuilder, App as ServiceApp } from "@spikard/node/service";
import { z } from "zod";

const app = new App();
const cors: CorsConfig = { allowedOrigins: ["https://example.com"] };

app.get("/health", () => ({ content: { status: "ok" } }));

const Order = z.object({ item: z.string(), quantity: z.number().int() }).refine((order) => order.item !== "none");

app
  .post(
    "/orders/{orderId:int}",
    {
      body: Order,
      query: z.object({ page: z.number().int().default(1), tags: z.array(z.string()).optional() }),
      params: z.object({ orderId: z.number().int() }),
      middleware: {
        cors,
        compression: { gzip: true },
        bodyLimit: 1024,
        requestTimeout: 5,
        rateLimit: { requests: 10, burst: 20 },
        requestId: true,
        jwtAuth: { key: { type: "secret", secret: "a-secret-of-at-least-32-bytes-for-tests" }, leewaySecs: 0 },
        apiKeyAuth: { keys: ["key"], headerName: "X-API-Key" },
        authorization: { requiredScopes: ["orders:write"] },
      },
    },
    async (request) => {
      const quantity: number = request.body.quantity;
      const page: number = request.query.page;
      const orderId: number = request.params.orderId;
      return { statusCode: 201, content: { quantity, page, orderId } };
    },
  )
  .connect("/tunnel", {}, async () => ({ statusCode: 200 }))
  .trace("/trace", async (request) => ({ content: request.method }))
  .delete("/orders/{orderId}", { body: z.object({ reason: z.string() }) }, async (request) => {
    const reason: string = request.body.reason;
    return { content: { reason } };
  })
  .route("PATCH", "/orders", async () => ({ statusCode: 204 }))
  .route("PUT", "/orders", { body: Order }, async (request) => ({ content: request.body.item }))
  .route("GET", "/orders", { query: z.object({ page: z.number() }) }, async (request) => {
    const page: number = request.query.page;
    return { content: page };
  });

const code: ProblemCode = ProblemCode.ValidationError;
const problemStatus: number = problemCodeDetails[code].status;
void problemStatus;

// @ts-expect-error a misspelled code is a type error
const misspelled: ProblemCode = "validation_eror";
void misspelled;

const verb: Method = "GET";
app.route(verb, "/by-name", async () => ({}));

// Without a schema a parameter is a string and a query value is any JSON value.
app.get("/plain/{id}", {}, async (request) => {
  const id: string | undefined = request.params.id;
  return { content: { id, details: request.query.details ?? null } };
});

app.config({ ...serverConfigDefault(), port: 9000, maxBodySize: 1024 });

const service: ServiceApp = app.getServiceApp();
const raw = new RouteBuilder(ServiceMethod.Post, "/raw").bodyLimit(1024);
service.registerRoute(raw, async (_error, request) => ({ status_code: 200, content: request.body }));

const running: Promise<void> = app.run();
void running;

// @ts-expect-error the native constructor throws without a method and a path
new RouteBuilder();

// @ts-expect-error the low-level builder is an export of `@spikard/node/service` only
type RootRouteBuilder = import("@spikard/node").RouteBuilder;

// @ts-expect-error a GET route cannot declare a request body
app.get("/body", { body: Order }, async () => ({}));

// @ts-expect-error the same holds for a route given by name
app.route("GET", "/body", { body: Order }, async () => ({}));

// @ts-expect-error an unknown option is a type error
app.get("/typo", { bodyLimits: 1 }, async () => ({}));

// @ts-expect-error a middleware setting goes in `middleware`
app.get("/flat", { bodyLimit: 1 }, async () => ({}));

// @ts-expect-error an unknown middleware setting is a type error
app.get("/typo", { middleware: { bodyLimits: 1 } }, async () => ({}));

const configured = new App({ config: { port: 9000 } });
void configured;

// @ts-expect-error an unknown constructor option is a type error
new App({ port: 9000 });

app.post("/typed", { body: Order }, async (request) => {
  // @ts-expect-error the body has the type of its schema
  return { content: request.body.missing };
});

// @ts-expect-error the server configuration is typed
app.config({ port: "9000" });

// @ts-expect-error the native class with this method is not what the package exports as `App`
app.registerGraphqlRoute("/graphql", "POST", "query_only");
