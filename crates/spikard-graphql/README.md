# spikard-graphql

GraphQL support for Spikard with `async-graphql` integration — SDL schema parsing, query execution, introspection, and `Handler` trait integration.

> [!IMPORTANT]
> **Preview crate.** The Spikard [stability policy](https://goldziher.github.io/spikard/concepts/versioning/#exemptions) does not cover this crate. Any release may break its API, and
> it stays below 1.0 when the stable Spikard crates reach 1.0.0.

For framework documentation and usage examples, see the [Spikard repository](https://github.com/Goldziher/spikard).

## Defaults

`GraphQLExecutor::new` takes an `async_graphql::Schema::build(...)` builder and applies these settings:

| Setting              | Default | Change it with                         |
| -------------------- | ------- | -------------------------------------- |
| Introspection        | off     | `SchemaConfig::development()`          |
| Query depth          | 15      | `SchemaConfig::set_depth_limit`        |
| Query complexity     | 1000    | `SchemaConfig::set_complexity_limit`   |

Pass the changed `SchemaConfig` to `GraphQLExecutor::with_config`. A limit of `0` means unlimited, except that
documents nested more than 64 levels deep are always rejected.

The size of a request body is limited by the `body_limit` of the route, or else by `ServerConfig::max_body_size`.
An unset `max_body_size` (`None`) is 1 MiB, and `0` turns the limit off.

Rejected documents answer 200 with a GraphQL `errors` array whose `extensions.code` is
`GRAPHQL_DEPTH_LIMIT_EXCEEDED`, `GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED` or `GRAPHQL_INTROSPECTION_DISABLED`. Malformed
and oversized requests answer with an RFC 9457 problem document.

## Requests

`GraphQLHandler` runs queries and mutations over POST with a JSON body. On a GET route it reads `query`, `variables`
and `operationName` from the URL and runs queries only. A resolver reads the headers, cookies, dependencies and JWT
claims of the request with `ctx.data::<GraphQLRequestContext>()`.

## License

MIT — see [LICENSE](https://github.com/Goldziher/spikard/blob/main/LICENSE).
