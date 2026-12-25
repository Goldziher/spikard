# WebSocket

The server asks for a name and greets each one that the client sends. The factory creates one handler for each connection,
so every client has a count of its own.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin websocket
```

The server listens on `http://127.0.0.1:8000`.

Connect with a WebSocket client, for example `websocat`, and send a message:

```bash
echo '{"name":"Ada"}' | websocat -n ws://127.0.0.1:8000/greetings
```

```json
{"question":"What is your name?"}
{"greeting":"Hello, Ada!","number":1}
```
