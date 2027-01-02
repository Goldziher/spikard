```typescript
const client = await TestClient.fromApp(app);
onTestFinished(() => client.close());

const response = await client.post("/sum", { json: { numbers: [4, 5] } });

expect(response.status).toBe(200);
expect(await response.json()).toEqual({ sum: 9 });
```
