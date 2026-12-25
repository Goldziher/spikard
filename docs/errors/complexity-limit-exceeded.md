<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Complexity Limit Exceeded

The GraphQL operation selects more than the complexity limit of the schema allows. No resolver ran.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/complexity-limit-exceeded` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_COMPLEXITY_LIMIT_EXCEEDED",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/complexity-limit-exceeded"
      },
      "message": "Query complexity limit exceeded"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Select fewer fields, or split the operation. The server sets the limit with `SchemaConfig::set_complexity_limit`. For a schema built from SDL, the setting is `DynamicSchemaConfig::max_complexity`, and `extensions` has only the `code`.

[All problem codes](../errors.md)
