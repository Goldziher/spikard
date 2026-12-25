<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Introspection Disabled

The GraphQL operation selects `__schema` or `__type`, and the schema has introspection turned off.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_INTROSPECTION_DISABLED` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/introspection-disabled` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_INTROSPECTION_DISABLED",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/introspection-disabled"
      },
      "message": "GraphQL introspection is disabled"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Get the schema from its owner, or turn introspection on in the server with `SchemaConfig::set_introspection_enabled`. It is off by default. For a schema built from SDL, the setting is `DynamicSchemaConfig::introspection_enabled`, and the error is an unknown field without `extensions`.

[All problem codes](../errors.md)
