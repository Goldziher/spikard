/** Failures answered as RFC 9457 problem details. */

// region: app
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
// endregion
