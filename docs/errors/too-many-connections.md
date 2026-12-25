<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Too Many Connections

The server has reached its limit of open connections.

| Member | Value |
| --- | --- |
| `code` | `too_many_connections` |
| `status` | `503` |
| `type` | `https://goldziher.github.io/spikard/errors/too-many-connections` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/too-many-connections",
  "title": "Too Many Connections",
  "status": 503,
  "detail": "The server has reached its connection limit",
  "code": "too_many_connections"
}
```

## What to do

Close connections that are not used, then connect again later.

[All problem codes](../errors.md)
