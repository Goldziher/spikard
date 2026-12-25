# Hello world

> [!WARNING]
> The tests do not compile with the current source. See [Java examples](../README.md).

One route that reads a path parameter and returns JSON.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
mvn -q -f examples/java/pom.xml compile exec:exec -Dexample=helloworld.Main
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{"message":"Hello, Ada!"}
```
