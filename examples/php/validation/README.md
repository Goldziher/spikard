# Validation

> [!WARNING]
> This program does not work with the current source. See [PHP examples](../README.md).

The request body is checked against the constructor of a class before the handler runs.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
php examples/php/validation/app.php
```

The server listens on `http://127.0.0.1:8000`.

A valid order gets status 200:

```bash
curl http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":2}'
```

```json
{"item":"tea","quantity":2}
```

An order with values that are missing or of another type gets status 422 and never reaches the handler. The `errors`
array names every invalid field:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"quantity":"two"}'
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

The check covers the names and types of the parameters. It does not know constraints such as a minimum length.
