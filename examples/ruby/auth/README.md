# Authentication

`/account` needs a JWT, `/admin` needs a JWT with the `admin` role, and `/report` needs an API key. The app reads
both secrets from the environment and does not start without them.

Run it from the repository root:

```bash
export JWT_SECRET="$(openssl rand -hex 32)" API_KEY="$(openssl rand -hex 32)"
export BUNDLE_GEMFILE=examples/ruby/Gemfile
bundle exec ruby examples/ruby/auth/app.rb
```

The server listens on `http://127.0.0.1:8000`.

In another terminal, export the same three values. Call a route without credentials:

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
TOKEN="$(bundle exec ruby -r jwt -e 'puts JWT.encode({ sub: "ada", exp: Time.now.to_i + 600, roles: ["admin"] }, ENV.fetch("JWT_SECRET"), "HS256")')"
curl http://127.0.0.1:8000/admin -H "authorization: Bearer $TOKEN"
```

```json
{"users":3}
```

A valid token without the `admin` role gets status 403 from `/admin`.
