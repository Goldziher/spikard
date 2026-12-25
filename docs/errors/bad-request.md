<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Bad Request

The request is malformed, for example its body is not valid JSON.

| Member | Value |
| --- | --- |
| `code` | `bad_request` |
| `status` | `400` |
| `type` | `https://goldziher.github.io/spikard/errors/bad-request` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/bad-request",
  "title": "Bad Request",
  "status": 400,
  "detail": "Invalid JSON in request body",
  "code": "bad_request"
}
```

## What to do

Correct the syntax of the request; `detail` says which part could not be read. Do not send the same request again.

[All problem codes](../errors.md)
