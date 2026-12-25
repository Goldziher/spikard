```typescript
import { App } from "@spikard/node";

const app = new App();

app.get("/health", {}, async () => {
  return { content: { status: "ok" } };
});

app.delete("/users/{id:int}", {}, async (req) => {
  return { content: { deleted: Number(req.params.id) } };
});
```
