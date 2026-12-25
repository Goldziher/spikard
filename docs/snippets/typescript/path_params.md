```typescript
import { App } from "@spikard/node";

const app = new App();

app.get("/orders/{orderId:int}", {}, async (req) => {
  return {
    content: { id: Number(req.params.orderId), details: req.query.details ?? null },
  };
});
```
