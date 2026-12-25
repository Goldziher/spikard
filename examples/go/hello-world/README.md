# Hello world

> [!WARNING]
> This program does not work with the current source. See [Go examples](../README.md).

One route that reads a path parameter and returns JSON.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
go -C examples/go run ./hello-world
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{"message":"Hello, Ada!"}
```
