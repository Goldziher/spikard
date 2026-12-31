# Validation

> [!WARNING]
> This program does not work with the published 0.18 package. See [C# examples](../README.md).

The request body is checked against a JSON Schema before the handler runs.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
dotnet run --project examples/csharp/validation
```

The server listens on `http://127.0.0.1:8000`.

A valid order gets status 200:

```bash
curl http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":2}'
```

```json
{"item":"tea","quantity":2}
```

An order with values that are too small or too short gets status 422 and never reaches the handler. The `errors`
array names every invalid field:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"","quantity":0}'
```

```text
422
```

A body that is not JSON gets status 400:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":'
```

```text
400
```
