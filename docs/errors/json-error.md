<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->

# GraphQL JSON Error

A JSON value inside a GraphQL operation cannot be read.

!!! warning "Rust-only preview"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `JSON_ERROR` |
| `status` | `200` |
| `type` | `https://goldziher.github.io/spikard/errors/json-error` |

## Example

```json
{
  "errors": [
    {
      "extensions": {
        "code": "JSON_ERROR",
        "status": 200,
        "type": "https://goldziher.github.io/spikard/errors/json-error"
      },
      "message": "JSON error: the value of `filter` is not valid JSON"
    }
  ]
}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `200`.

## What to do

Correct the JSON value. Only application code that returns `GraphQLError::JsonError` sends this type: Spikard answers a request body that is not valid JSON with the problem code `bad_request`.

[All problem codes](../errors.md)
