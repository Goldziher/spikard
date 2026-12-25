# Authentication

> [!WARNING]
> This program does not work with the current source. See [PHP examples](../README.md).

`/account` needs a JWT, `/admin` needs a JWT with the `admin` role, and `/report` needs an API key. The app reads
both secrets from the environment and does not start without them.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
export JWT_SECRET="$(openssl rand -hex 32)" API_KEY="$(openssl rand -hex 32)"
php examples/php/auth/app.php
```

The server listens on `http://127.0.0.1:8000`.

In another terminal, export the same two values. Call a route without credentials:

```bash
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8000/account
```

```text
401
```

Send the API key:

```bash
curl http://127.0.0.1:8000/report -H "x-api-key: $API_KEY"
```

```json
{"orders":12}
```

Sign a token with the `admin` role and send it:

```bash
TOKEN="$(php -r 'require "examples/php/vendor/autoload.php"; echo Firebase\JWT\JWT::encode(["sub" => "ada", "exp" => time() + 600, "roles" => ["admin"]], getenv("JWT_SECRET"), "HS256");')"
curl http://127.0.0.1:8000/admin -H "authorization: Bearer $TOKEN"
```

```json
{"users":3}
```

A valid token without the `admin` role gets status 403 from `/admin`.
