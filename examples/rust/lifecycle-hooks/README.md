# Lifecycle hooks

An `on_request` hook answers before the handler when a header is missing, and an `on_response` hook adds a header.
Hooks are registered on the app and run only on the routes that name them.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin lifecycle-hooks
```

The server listens on `http://127.0.0.1:8000`.

With the header, the handler runs:

```bash
curl http://127.0.0.1:8000/projects -H 'x-tenant: acme'
```

```json
{"projects":["apollo"]}
```

Without it, the hook answers:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/projects
```

```text
400
```

`/health` names no hook:

```bash
curl http://127.0.0.1:8000/health
```

```json
{"status":"ok"}
```
