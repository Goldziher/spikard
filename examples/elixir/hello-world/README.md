# Hello world

> [!WARNING]
> This program does not work with the current source. See [Elixir examples](../README.md).

One route that reads a path parameter and returns JSON.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
cd examples/elixir
mix run hello-world/app.exs
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{"message":"Hello, Ada!"}
```
