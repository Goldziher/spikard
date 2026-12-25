# OpenAPI-generated project

A server whose models, routes and client come from [`openapi.yaml`](openapi.yaml), with one handler written by hand.

This command wrote [`api/`](api/). Run it in this directory, with `spikard` from the `spikard-cli` crate:

```bash
spikard generate openapi openapi.yaml --lang rust --output api
```

The generator owns `mod.rs`, `models.rs`, `routes.rs`, `client.rs` and `tests.rs`: run the command again after a change to the
document, and add `--check` in CI to fail when they are out of date. It writes `handlers.rs` once and never overwrites it, so
[`api/handlers.rs`](api/handlers.rs) holds the code of the application.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin openapi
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
