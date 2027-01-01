# Testing

`build_app` returns the application, so a test can call it in process with `spikard::testing::TestServer`, which needs
the Cargo feature `testing` of `spikard`. A second test
runs the program on a free port. Both are in `test.rs`.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin testing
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
cargo test --package spikard-examples testing::
```

The summary line reports `2 passed`.
