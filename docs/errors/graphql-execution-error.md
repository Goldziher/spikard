<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Execution Error

The GraphQL operation failed while it was executed.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_EXECUTION_ERROR` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/graphql-execution-error` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_EXECUTION_ERROR",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/graphql-execution-error"
      },
      "message": "execution error: the order service did not answer"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Read `message`. Only application code that returns `GraphQLError::ExecutionError` sends this type: for an error of a resolver, Spikard sends the message and the path of the field without this type.

[All problem codes](../errors.md)
