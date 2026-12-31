# AsyncAPI-generated project

A WebSocket server whose models and routes come from [`asyncapi.yaml`](asyncapi.yaml), with one handler written by hand.

This command wrote [`api/`](api/). Run it in this directory, with `spikard` from the `spikard-cli` crate:

```bash
spikard generate asyncapi asyncapi.yaml --lang rust --out ./api
```

The generator owns `mod.rs`, `models.rs`, `routes.rs` and `tests.rs`. It writes `handlers.rs` once and never overwrites it,
so [`api/handlers.rs`](api/handlers.rs) holds the code of the application.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin asyncapi
```

The server listens on `ws://127.0.0.1:8000`. Each message on `/chat/{roomId}` is answered with the room and the number of
the message on its connection. The message

```json
{"text":"hello"}
```

sent to `/chat/tea` gets the answer

```json
{"text":"tea #1: hello"}
```
