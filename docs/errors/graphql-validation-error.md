<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Validation Failed

The GraphQL document is not valid, for example because it is empty.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_VALIDATION_FAILED` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/graphql-validation-error` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_VALIDATION_FAILED",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/graphql-validation-error"
      },
      "message": "GraphQL validation error: Query string cannot be empty"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Send a document with at least one operation. When the document does not match the schema, for example because a field is unknown, Spikard sends the message and the location without `extensions`.

[All problem codes](../errors.md)
