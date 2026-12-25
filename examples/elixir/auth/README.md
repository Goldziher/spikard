# Authentication

`/account` needs a JWT, `/admin` needs a JWT with the `admin` role, and `/report` needs an API key. The app reads
both secrets from the environment and does not start without them.

Run it from the repository root, after the [setup](../README.md#setup):

```bash
export JWT_SECRET="$(openssl rand -hex 32)" API_KEY="$(openssl rand -hex 32)"
cd examples/elixir
mix run auth/app.exs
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
b64() { openssl base64 -A | tr '+/' '-_' | tr -d '='; }
CLAIMS="$(printf '{"alg":"HS256","typ":"JWT"}' | b64).$(printf '{"sub":"ada","exp":%d,"roles":["admin"]}' "$(($(date +%s) + 600))" | b64)"
TOKEN="$CLAIMS.$(printf %s "$CLAIMS" | openssl dgst -sha256 -hmac "$JWT_SECRET" -binary | b64)"
curl http://127.0.0.1:8000/admin -H "authorization: Bearer $TOKEN"
```

```json
{"users":3}
```

A valid token without the `admin` role gets status 403 from `/admin`.
