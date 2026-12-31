# Hello world

> [!WARNING]
> This program does not work with the published 0.18 package. See [C# examples](../README.md).

One route that reads a path parameter and returns JSON.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
dotnet run --project examples/csharp/hello-world
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{"message":"Hello, Ada!"}
```
