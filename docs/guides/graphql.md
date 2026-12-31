# GraphQL

The `spikard-graphql` crate connects an [async-graphql](https://async-graphql.rs/) schema to a Spikard route in
Rust.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding can serve a
    GraphQL route.

## Serve a schema (Rust)

Describe the schema with async-graphql, wrap it in a `GraphQLHandler`, and register it like any other route. The GET
route is optional.

```rust
use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
use spikard::{App, Handler, get, post};
use spikard_graphql::{GraphQLExecutor, GraphQLHandler};
use std::sync::Arc;

struct Query;

#[Object]
impl Query {
    async fn hello(&self) -> &str {
        "Hello, World!"
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let builder = Schema::build(Query, EmptyMutation, EmptySubscription);
    let executor = Arc::new(GraphQLExecutor::new(builder));
    let handler: Arc<dyn Handler> = Arc::new(GraphQLHandler::new(executor));

    let mut app = App::new();
    app.route(post("/graphql"), Arc::clone(&handler))?;
    app.route(get("/graphql"), handler)?;
    app.run().await?;
    Ok(())
}
```

## Send a request

A `POST` request has a JSON body with the query, its variables and the operation name. Its content type must be
`application/json` or end in `+json`.

```bash
curl -X POST http://localhost:8000/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "{ hello }", "variables": {}, "operationName": null}'
```

A `GET` request has the same values in the URL parameters `query`, `variables` (JSON text) and `operationName`:

```bash
curl -G http://localhost:8000/graphql --data-urlencode 'query={ hello }'
```

Only a query runs over `GET`. A mutation gets a `405` response with `Allow: POST`, and nothing is executed.

Subscriptions and batches of operations are not supported.

## Read the request in a resolver

Every resolver can read the HTTP request from the async-graphql context:

```rust
use async_graphql::{Context, Object};
use spikard_graphql::GraphQLRequestContext;

struct Query;

#[Object]
impl Query {
    async fn tenant(&self, ctx: &Context<'_>) -> async_graphql::Result<Option<String>> {
        let context = ctx.data::<GraphQLRequestContext>()?;
        let tenant = context.request().header("x-tenant");
        Ok(tenant.and_then(|value| value.to_str().ok()).map(str::to_string))
    }
}
```

`request()` returns the `RequestData` of the route: headers, cookies, path parameters and the dependencies that
the route declares. `claims()` returns the claims of the token when JWT authentication is on.

## Errors

An error about the GraphQL document answers `200` with the GraphQL `errors` array. This covers syntax errors, unknown
fields, exceeded limits and errors from resolvers. The array stands next to any data that did resolve:

```json
{
  "data": null,
  "errors": [{ "message": "User not found", "path": ["user"] }]
}
```

A request that is not a valid GraphQL request answers with a problem document (`application/problem+json`):

| Status | Cause                                                                    |
| ------ | ------------------------------------------------------------------------ |
| 400    | The JSON or the URL is malformed                                         |
| 405    | The operation over `GET` is not a query                                  |
| 413    | The body is larger than the limit                                        |
| 415    | The content type of a `POST` body is not JSON                            |
| 422    | `query` is missing or `variables` is not an object                       |
| 500    | The server failed; the log has the cause                                 |

## Limits

`GraphQLExecutor::new` applies these limits. A query that breaks one is rejected before any resolver runs, with a code in
`errors[0].extensions.code`.

| Setting          | Default | Code                                | Method of `SchemaConfig`          |
| ---------------- | ------- | ----------------------------------- | --------------------------------- |
| Query depth      | 15      | `GRAPHQL_DEPTH_LIMIT_EXCEEDED`      | `set_depth_limit(20)`             |
| Query complexity | 1000    | `GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED` | `set_complexity_limit(5000)`      |
| Introspection    | off     | `GRAPHQL_INTROSPECTION_DISABLED`    | `set_introspection_enabled(true)` |

Pass your own configuration to change them:

```rust
use async_graphql::{EmptyMutation, EmptySubscription, Schema};
use spikard_graphql::{GraphQLExecutor, SchemaConfig};

let mut config = SchemaConfig::default();
config.set_depth_limit(20).set_complexity_limit(5000);

let builder = Schema::build(Query, EmptyMutation, EmptySubscription);
let executor = GraphQLExecutor::with_config(builder, &config);
```

- A limit of `0` means no limit, but a document nested more than 64 levels deep is always rejected.
- `SchemaConfig::development()` turns introspection on and keeps the other limits.
- `GraphQLExecutor::with_introspection(schema, false)` takes a finished schema. Only the limits already set on that schema
  apply.

The size of a request body is limited by the `body_limit` of the route, or else by `max_body_size` of the server.
An unset `max_body_size` (`None`) is 1 MiB, and `0` turns the limit off.

## See also

- [GraphQL specification](https://graphql.org/learn/)
- [ADR 0013: GraphQL HTTP Integration](../adr/0013-graphql-http-integration.md)
- [Routing](./routing.md)
