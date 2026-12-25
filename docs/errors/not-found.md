<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Resource Not Found

No route or resource matches the request.

| Member | Value |
| --- | --- |
| `code` | `not_found` |
| `status` | `404` |
| `type` | `https://goldziher.github.io/spikard/errors/not-found` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/not-found",
  "title": "Resource Not Found",
  "status": 404,
  "detail": "No route matches the request",
  "code": "not_found"
}
```

## What to do

Check the path of the request and the prefix of the server. When a handler sends this code, the resource does not exist.

[All problem codes](../errors.md)
