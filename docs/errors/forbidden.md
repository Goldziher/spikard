<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Forbidden

The caller is authenticated but not permitted to do this.

| Member | Value |
| --- | --- |
| `code` | `forbidden` |
| `status` | `403` |
| `type` | `https://goldziher.github.io/spikard/errors/forbidden` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/forbidden",
  "title": "Forbidden",
  "status": 403,
  "detail": "The authenticated caller does not satisfy this route's authorization requirement",
  "code": "forbidden"
}
```

## What to do

Use an identity that has the role, scope or permission of the route. New credentials for the same identity do not help.

[All problem codes](../errors.md)
