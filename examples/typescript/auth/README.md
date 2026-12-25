# Authentication

> [!WARNING]
> An older version of the package ignores the authentication options and answers every request. Build the package from
> this repository, and check that a request without credentials gets the status 401.

`/account` needs a JWT, `/admin` needs a JWT with the `admin` role, and `/report` needs an API key. The app reads
both secrets from the environment and does not start without them.

Run it from the repository root:

```bash
export JWT_SECRET="$(openssl rand -hex 32)" API_KEY="$(openssl rand -hex 32)"
node examples/typescript/auth/app.ts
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
TOKEN="$(node -e '
const encode = (part) => Buffer.from(JSON.stringify(part)).toString("base64url");
const claims = { sub: "ada", exp: Math.floor(Date.now() / 1000) + 600, roles: ["admin"] };
const signed = `${encode({ alg: "HS256", typ: "JWT" })}.${encode(claims)}`;
const signature = crypto.createHmac("sha256", process.env.JWT_SECRET).update(signed).digest("base64url");
console.log(`${signed}.${signature}`);
')"
curl http://127.0.0.1:8000/admin -H "authorization: Bearer $TOKEN"
```

```json
{"users":3}
```

A valid token without the `admin` role gets status 403 from `/admin`.
