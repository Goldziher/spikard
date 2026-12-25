# Testing

A route decorator returns the handler unchanged, so a test can await the handler without a server. A second test runs
the program on a free port. Both are in `tests/test_testing.py`.

Run it from the repository root:

```bash
uv run python examples/python/testing/app.py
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
uv run pytest examples/python/testing
```

The summary line reports `2 passed`. The package has no in-process test client for an application yet, see
[#239](https://github.com/Goldziher/spikard/issues/239).
