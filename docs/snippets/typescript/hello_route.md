```typescript
import { App } from "@spikard/node";

const app = new App();

app.get("/users/{id:int}", {}, async (req) => {
  return { content: { id: Number(req.params.id), name: "Alice" } };
});

app.run(); // listens on 127.0.0.1:8000
```
