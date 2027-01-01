```typescript
import { App } from "@spikard/node";

const app = new App();

const options = {
  middleware: {
    requestId: true,
    requestTimeout: 5,
    rateLimit: { requests: 10, burst: 20 },
  },
};

app.get("/reports", options, async () => {
  return { content: { status: "ok" } };
});
```
