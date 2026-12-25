```typescript
import { App } from "@spikard/node";
import { z } from "zod";

const app = new App();

const User = z.object({ id: z.number().int(), name: z.string() });

app.get("/users/{id:int}", {}, async (req) => {
  return { content: { id: Number(req.params.id), name: "Alice" } };
});

app.post("/users", { body: User }, async (req) => {
  return { content: req.body };
});

app.run(); // listens on 127.0.0.1:8000
```
