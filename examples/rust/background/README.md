# Background work

`POST /reports` answers `202` and leaves the work to a Tokio task. The task reports its end on a channel, so a test can
wait for it instead of sleeping for a fixed time. The `spikard` crate has no job queue of its own for a handler: the
task lives in the server process and is lost when the process stops.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin background
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/reports -H 'content-type: application/json' -d '{"id":7}'
```

```json
{"queued":7}
```

Run only the tests of this example:

```bash
cargo test --package spikard-examples background::
```

The summary line reports `2 passed`.
