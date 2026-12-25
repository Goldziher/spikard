<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Request Timeout

The request was not received or answered within the time limit.

| Member | Value |
| --- | --- |
| `code` | `request_timeout` |
| `status` | `408` |
| `type` | `https://goldziher.github.io/spikard/errors/request-timeout` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/request-timeout",
  "title": "Request Timeout",
  "status": 408,
  "detail": "The request did not complete within the time limit",
  "code": "request_timeout"
}
```

## What to do

Send the body faster, make the handler faster, or raise the time limit of the route. Repeat the request only when it is idempotent: the handler can have done part of its work.

[All problem codes](../errors.md)
