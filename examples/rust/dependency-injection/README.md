# Dependency injection

The server configuration provides a shared value and a factory that runs once per request. A route receives the
dependencies it names.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin dependency-injection
```

The server listens on `http://127.0.0.1:8000`.

Call it twice to see the factory run again:

```bash
curl http://127.0.0.1:8000/
curl http://127.0.0.1:8000/
```

```text
{"shop":"Corner Shop","visit":1}{"shop":"Corner Shop","visit":2}
```
