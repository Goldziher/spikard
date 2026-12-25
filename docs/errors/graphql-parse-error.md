<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL Parse Error

The text of the GraphQL document is not valid GraphQL syntax.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `GRAPHQL_PARSE_ERROR` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/graphql-parse-error` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "GRAPHQL_PARSE_ERROR",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/graphql-parse-error"
      },
      "message": "GraphQL parse error: expected a selection set at line 3"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Correct the syntax of the document. Only application code that returns `GraphQLError::ParseError` sends this type: for a document that does not parse, Spikard sends the message and the location without `extensions`.

[All problem codes](../errors.md)
