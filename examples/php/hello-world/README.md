# Hello world

> [!WARNING]
> This program does not work with the current source. See [PHP examples](../README.md).

One route that returns JSON.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
php examples/php/hello-world/app.php
```

The server listens on `http://127.0.0.1:8000`.

In another terminal:

```bash
curl http://127.0.0.1:8000/hello
```

```json
{"message":"Hello, World!"}
```

A handler registered with `get` receives no request, so this route has a fixed path. The
[error-handling](../error-handling/) example reads a path parameter, see
[#231](https://github.com/Goldziher/spikard/issues/231).
