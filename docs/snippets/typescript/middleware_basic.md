```typescript
import { App } from "@spikard/node";

const app = new App();

const options = {
  requestId: true,
  requestTimeout: 5,
  rateLimit: { perSecond: 10, burst: 20 },
};

app.get("/reports", options, async () => {
  return { content: { status: "ok" } };
});
```
