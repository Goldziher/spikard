<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Request Headers Too Large

The request headers are larger than the limit.

| Member | Value |
| --- | --- |
| `code` | `headers_too_large` |
| `status` | `431` |
| `type` | `https://goldziher.github.io/spikard/errors/headers-too-large` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/headers-too-large",
  "title": "Request Headers Too Large",
  "status": 431,
  "detail": "The request headers are too large",
  "code": "headers_too_large"
}
```

## What to do

Send fewer or shorter headers. Large cookies are the usual cause.

[All problem codes](../errors.md)
