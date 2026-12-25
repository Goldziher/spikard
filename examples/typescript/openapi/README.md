# OpenAPI-generated project

A server whose models, routes and client come from [`openapi.yaml`](openapi.yaml), with one handler written by hand.

This command wrote [`api/`](api/). Run it in this directory, with `spikard` from the `spikard-cli` crate:

```bash
spikard generate openapi openapi.yaml --lang typescript --output api
```

The generator owns `models.ts`, `routes.ts`, `client.ts` and `operations.test.ts`: run the command again after a change to the
document, and add `--check` in CI to fail when they are out of date. It writes `handlers.ts` once and never overwrites it, so
[`api/handlers.ts`](api/handlers.ts) holds the code of the application.

Run it from the repository root:

```bash
node examples/typescript/openapi/app.ts
```

The server listens on `http://127.0.0.1:8000`.

A valid order gets status 201:

```bash
curl http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":2}'
```

```json
{"item":"tea","total":6}
```

An order with a quantity below the `minimum` of the document gets status 422 and never reaches the handler:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":0}'
```

```text
422
```

The generated files import each other as `./routes.js`, for a compiler that writes JavaScript. `app.ts` points those imports
at the `.ts` files, so that Node.js can run the project directly. Vitest does that by itself.

The type declarations of `@spikard/node` do not export the `TypedRequest` and `TypedResponse` that `api/routes.ts` names yet,
so the project runs but does not type-check. Until then, `mise run examples:typescript` stops before the tests of this
project.
