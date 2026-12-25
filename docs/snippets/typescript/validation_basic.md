```typescript
import { App } from "@spikard/node";
import { z } from "zod";

const app = new App();

const Payment = z.object({ id: z.string(), amount: z.number() });

app.post("/payments", { body: Payment }, async (req) => {
  // An invalid body gets a 422 response and never reaches this handler.
  return { content: req.body };
});
```
