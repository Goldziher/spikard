# Error handling

> [!WARNING]
> This program does not work with the published 0.18 package. See [C# examples](../README.md).

A handler that throws a `SpikardHttpException` answers with RFC 9457 problem details.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
dotnet run --project examples/csharp/error-handling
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
404 application/problem+json; charset=utf-8
```

Order 2 has been shipped, so cancelling it gets status 409:

```bash
curl -s -X DELETE http://127.0.0.1:8000/orders/2 | jq -r '.code, .detail'
```

```text
conflict
A shipped order cannot be cancelled
```

`/export` fails with an exception the handler does not expect. The client gets status 500 without its text:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/export
```

```text
500
```
