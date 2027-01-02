# Dependency injection

One route that gets a dependency of the application and one that is created for each request.

Run it from the repository root:

```bash
uv run python examples/python/dependency-injection/app.py
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/stats
```

The response holds `app` (`orders`) and `token`, which differs in every response.
