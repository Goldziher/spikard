# Streaming

A WebSocket route that echoes, and a server-sent events route that resumes after `Last-Event-ID`. The tests in
`app.test.ts` serve the application with the test client of the package.

Run it from the repository root:

```bash
node examples/typescript/streaming/app.ts
```

The server listens on `http://127.0.0.1:8000`. In another terminal:

```bash
curl --no-buffer http://127.0.0.1:8000/count -H 'last-event-id: 4'
```

Run only the tests of this example:

```bash
pnpm --dir examples/typescript exec vitest run streaming
```

The summary reports 2 passed tests.
