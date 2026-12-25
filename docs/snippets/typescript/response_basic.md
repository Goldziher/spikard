```typescript
import { App } from "@spikard/node";

const app = new App();

app.get("/health", {}, async () => {
  return { content: { status: "ok" } }; // the status defaults to 200
});

app.post("/jobs", {}, async () => {
  return { statusCode: 202, content: { id: 1 }, headers: { location: "/jobs/1" } };
});
```
