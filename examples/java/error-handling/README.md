# Error handling

> [!WARNING]
> The tests do not compile with the current source. See [Java examples](../README.md).

The handlers answer a failure with RFC 9457 problem details and the matching status. A handler that throws gets a
problem from the package.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
mvn -q -f examples/java/pom.xml compile exec:exec -Dexample=errorhandling.Main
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

`/export` fails with an exception the handler does not expect. The client gets status 500 without its text:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/export
```

```text
500
```
