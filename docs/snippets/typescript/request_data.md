```typescript
import { App } from "@spikard/node";
import { z } from "zod";

const app = new App();

const Order = z.object({ item: z.string(), quantity: z.number().int() });

app.post("/orders/{orderId:int}", { body: Order }, async (req) => {
  return {
    content: {
      id: Number(req.params.orderId),
      item: req.body.item,
      quantity: req.body.quantity,
      client: req.headers["user-agent"] ?? null,
    },
  };
});
```
