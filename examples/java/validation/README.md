# Validation

The request body is checked against a JSON Schema before the handler runs. `RouteBuilder.requestSchemaJson` takes the
schema as JSON text, or as a value that Jackson serializes, such as a `Map`.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
mvn -q -f examples/java/pom.xml compile exec:exec -Dexample=validation.Main
```

The server listens on `http://127.0.0.1:8000`.

A valid order gets status 200:

```bash
curl http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"item":"tea","quantity":2}'
```

```json
{"item":"tea","quantity":2}
```

An order with a missing or invalid value gets status 422 and never reaches the handler. The `errors` array names every
invalid field:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/orders -H 'content-type: application/json' -d '{"quantity":0}'
```

```text
422
```
