<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Depth Limit Exceeded

The selections of the GraphQL operation are nested deeper than the depth limit of the schema allows. No resolver ran.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_DEPTH_LIMIT_EXCEEDED` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/depth-limit-exceeded` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_DEPTH_LIMIT_EXCEEDED",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/depth-limit-exceeded"
      },
      "message": "Query depth limit exceeded"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Nest fewer selections. The server sets the limit with `SchemaConfig::set_depth_limit`. For a schema built from SDL, the setting is `DynamicSchemaConfig::max_depth`, and `extensions` has only the `code`.

[All problem codes](../errors.md)
