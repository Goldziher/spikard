# Testing

> [!WARNING]
> The handler test does not compile with the current source, so both tests fail. See [Elixir examples](../README.md).

The handler is a module of its own in `calculator.exs`, so a test can call it without a server. A second test runs the
program on a free port. Both are in `../test/testing_test.exs`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
cd examples/elixir
mix run testing/app.exs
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
mix test test/testing_test.exs
```

The output reports `2 tests, 0 failures`. The package has no in-process test client for an application yet, see
[#239](https://github.com/Goldziher/spikard/issues/239).
