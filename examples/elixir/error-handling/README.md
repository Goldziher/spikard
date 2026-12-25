# Error handling

> [!WARNING]
> This program does not work with the current source. See [Elixir examples](../README.md).

The handlers answer a failure with RFC 9457 problem details and the matching status.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
cd examples/elixir
mix run error-handling/app.exs
```

The server listens on `http://127.0.0.1:8000`.

An order that exists:

```bash
curl http://127.0.0.1:8000/orders/1
```

```json
{"status":"open"}
```

An unknown order gets status 404:

```bash
curl -s -o /dev/null -w '%{http_code} %{content_type}\n' http://127.0.0.1:8000/orders/9
```

```text
404 application/problem+json
```

Order 2 has been shipped, so cancelling it gets status 409:

```bash
curl -X DELETE http://127.0.0.1:8000/orders/2
```

```json
{"detail":"A shipped order cannot be cancelled","status":409,"title":"Order Already Shipped","type":"https://example.com/problems/order-shipped"}
```

The package has no error type for a handler yet, so the example builds the problem itself, see
[#234](https://github.com/Goldziher/spikard/issues/234).
