# GraphQL

The `spikard-graphql` crate connects an [async-graphql](https://async-graphql.rs/) schema to a Spikard route in
Rust.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding can call a resolver
    that you write. Some bindings export `registerGraphqlRoute` and `registerGraphqlSdlRoute`: they serve built-in test
    schemas and fixed data, for the tests of Spikard itself.

## Serve a schema (Rust)

Build the schema with async-graphql, wrap it in a `GraphQLHandler`, and register it like any other route.

```rust
use async_graphql::{EmptyMutation, EmptySubscription, Object, Schema};
use spikard::{App, Handler, post};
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
    let schema = Schema::build(Query, EmptyMutation, EmptySubscription)
        .limit_complexity(5000)
        .limit_depth(50)
        .finish();
    let executor = Arc::new(GraphQLExecutor::new(schema));
    let handler: Arc<dyn Handler> = Arc::new(GraphQLHandler::new(executor));

    let mut app = App::new();
    app.route(post("/graphql"), handler)?;
    app.run().await?;
    Ok(())
}
```

## Send a request

The endpoint accepts a `POST` request whose JSON body holds the query, its variables and the operation name.

```bash
curl -X POST http://localhost:8000/graphql \
  -H "Content-Type: application/json" \
  -d '{"query": "{ hello }", "variables": {}, "operationName": null}'
```

## Errors

A query that fails to resolve returns its errors in the response body, next to any data that did resolve:

```json
{
  "data": null,
  "errors": [{ "message": "User not found" }]
}
```

## Limits

- `limit_complexity` and `limit_depth` reject queries that cost too much to run.
- `GraphQLExecutor::with_introspection(schema, false)` turns schema introspection off.

## See also

- [GraphQL specification](https://graphql.org/learn/)
- [ADR 0013: GraphQL HTTP Integration](../adr/0013-graphql-http-integration.md)
- [Routing](./routing.md)
