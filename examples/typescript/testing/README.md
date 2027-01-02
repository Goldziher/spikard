# Testing

The handlers are in `handlers.ts`, which a test can import without starting the server. A second test runs the program
on a free port. A third sends a request with `TestClient`. All are in `app.test.ts`.

Run it from the repository root:

```bash
node examples/typescript/testing/app.ts
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/sum -H 'content-type: application/json' -d '{"numbers":[1,2,3]}'
```

```json
{"sum":6}
```

Run only the tests of this example:

```bash
pnpm --dir examples/typescript exec vitest run testing
```

The summary reports `3 passed`.
