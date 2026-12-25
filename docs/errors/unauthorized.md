<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Unauthorized

The credentials are missing or invalid.

| Member | Value |
| --- | --- |
| `code` | `unauthorized` |
| `status` | `401` |
| `type` | `https://goldziher.github.io/spikard/errors/unauthorized` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/unauthorized",
  "title": "Unauthorized",
  "status": 401,
  "detail": "The credentials are missing or invalid",
  "code": "unauthorized"
}
```

## What to do

Send valid credentials in the header that the route expects. Get a new token when the old one has expired. The response does not say which check failed; the server knows.

[All problem codes](../errors.md)
