# Testing

> [!WARNING]
> This program does not work with the current source. See [Go examples](../README.md).

The handler is a function, so a test can call it without a server. A second test serves the app on a free port. Both are
in `main_test.go`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
go -C examples/go run ./testing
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
go -C examples/go test -v ./testing
```

The output has two lines that start with `--- PASS`.
