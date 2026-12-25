<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Rate Limit Exceeded

Too many requests; the `Retry-After` header says when to try again.

| Member | Value |
| --- | --- |
| `code` | `rate_limited` |
| `status` | `429` |
| `type` | `https://goldziher.github.io/spikard/errors/rate-limited` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/rate-limited",
  "title": "Rate Limit Exceeded",
  "status": 429,
  "detail": "Too many requests; try again later",
  "code": "rate_limited"
}
```

## What to do

Wait for the number of seconds in the `Retry-After` header, then send the request again.

[All problem codes](../errors.md)
