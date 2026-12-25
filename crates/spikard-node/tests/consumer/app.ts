import { App, type CorsConfig, Method, RouteBuilder as PackageRouteBuilder, serverConfigDefault } from "@spikard/node";
import { App as ServiceApp, RouteBuilder } from "@spikard/node/service";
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
      cors,
      compression: { gzip: true },
      bodyLimit: 1024,
      requestTimeout: 5,
      rateLimit: { perSecond: 10, burst: 20 },
      requestId: true,
      jwtAuth: { enabled: true, algorithm: "HS256", leeway: 0 },
      apiKeyAuth: { enabled: true, keys: [], headerName: "X-API-Key" },
      authorization: { requiredScopes: ["orders:write"] },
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
  .registerRoute("PATCH", "/orders", async () => ({ statusCode: 204 }));

// Without a schema a parameter is a string and a query value is any JSON value.
app.get("/plain/{id}", {}, async (request) => {
  const id: string | undefined = request.params.id;
  return { content: { id, details: request.query.details ?? null } };
});

app.config({ ...serverConfigDefault(), port: 9000, maxBodySize: 1024 });

const service: ServiceApp = app.getServiceApp();
const raw = new RouteBuilder(Method.Post, "/raw").bodyLimit(1024);
service.registerRoute(raw, async (_error, request) => ({ status_code: 200, content: request.body }));
service.registerRoute(new PackageRouteBuilder(Method.Get, "/raw"), async () => ({ status_code: 204 }));

const running: Promise<void> = app.run();
void running;
void Method.Get;

// @ts-expect-error the native constructor throws without a method and a path
new RouteBuilder();

// @ts-expect-error the package entry declares the same constructor
new PackageRouteBuilder();

// @ts-expect-error an unknown option is a type error
app.get("/typo", { bodyLimits: 1 }, async () => ({}));

app.post("/typed", { body: Order }, async (request) => {
  // @ts-expect-error the body has the type of its schema
  return { content: request.body.missing };
});

// @ts-expect-error the server configuration is typed
app.config({ port: "9000" });

// @ts-expect-error the native class with this method is not what the package exports as `App`
app.registerGraphqlRoute("/graphql", Method.Post, "query_only");
