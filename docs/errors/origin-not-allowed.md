<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Origin Not Allowed

The `Origin` header is not in the list of allowed origins.

| Member | Value |
| --- | --- |
| `code` | `origin_not_allowed` |
| `status` | `403` |
| `type` | `https://goldziher.github.io/spikard/errors/origin-not-allowed` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/origin-not-allowed",
  "title": "Origin Not Allowed",
  "status": 403,
  "detail": "CORS request from origin 'https://example.org' not allowed",
  "code": "origin_not_allowed"
}
```

## What to do

Add the origin to the allowed origins of the route, with its scheme and port. A client that is not a browser can leave out the `Origin` header.

[All problem codes](../errors.md)
