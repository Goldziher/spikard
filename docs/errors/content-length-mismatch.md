<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Content-Length header mismatch

The `Content-Length` header does not match the size of the body.

| Member | Value |
| --- | --- |
| `code` | `content_length_mismatch` |
| `status` | `400` |
| `type` | `https://goldziher.github.io/spikard/errors/content-length-mismatch` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/content-length-mismatch",
  "title": "Content-Length header mismatch",
  "status": 400,
  "detail": "Content-Length header does not match actual body size",
  "code": "content_length_mismatch"
}
```

## What to do

Let the HTTP client set `Content-Length`, or set it to the number of bytes in the body, not the number of characters.

[All problem codes](../errors.md)
