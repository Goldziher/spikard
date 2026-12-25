<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Payload Too Large

The body is larger than the limit.

| Member | Value |
| --- | --- |
| `code` | `payload_too_large` |
| `status` | `413` |
| `type` | `https://goldziher.github.io/spikard/errors/payload-too-large` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/payload-too-large",
  "title": "Payload Too Large",
  "status": 413,
  "detail": "The request body exceeds the limit of 1048576 bytes",
  "code": "payload_too_large"
}
```

## What to do

Send a smaller body, or raise the body limit of the route.

[All problem codes](../errors.md)
