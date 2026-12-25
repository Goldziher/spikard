<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Service Unavailable

The server is not ready to process requests.

| Member | Value |
| --- | --- |
| `code` | `service_unavailable` |
| `status` | `503` |
| `type` | `https://goldziher.github.io/spikard/errors/service-unavailable` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/service-unavailable",
  "title": "Service Unavailable",
  "status": 503,
  "detail": "The server is not ready",
  "code": "service_unavailable"
}
```

## What to do

Send the request again later, and wait longer after each attempt.

[All problem codes](../errors.md)
