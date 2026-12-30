/** A request body checked against a zod schema. */

// region: app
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
// endregion
