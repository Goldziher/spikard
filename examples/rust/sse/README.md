# Server-sent events

An event producer sends a numbered event five times a second.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin sse
```

The server listens on `http://127.0.0.1:8000`.

Stop the stream with Ctrl+C:

```bash
curl -N http://127.0.0.1:8000/ticks
```

```text
data: {"count":1}
event: tick
id: 1

data: {"count":2}
event: tick
id: 2
```

All connections share one producer today, so two clients each receive part of the events. See
[#187](https://github.com/Goldziher/spikard/issues/187).
