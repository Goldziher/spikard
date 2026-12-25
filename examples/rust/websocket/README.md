# WebSocket

A handler receives each JSON message and returns the reply. A message without a `name` gets no reply.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin websocket
```

The server listens on `http://127.0.0.1:8000`.

Connect with a WebSocket client, for example `websocat`, and send a message:

```bash
echo '{"name":"Ada"}' | websocat -n1 ws://127.0.0.1:8000/greetings
```

```json
{"greeting":"Hello, Ada!"}
```
