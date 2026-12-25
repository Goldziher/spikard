# Hello world

One route that reads a path parameter and returns JSON.

Run it from the repository root:

```bash
uv run python examples/python/hello-world/app.py
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello/Ada
```

```json
{"message":"Hello, Ada!"}
```
