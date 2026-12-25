<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Multipart Field Too Large

A text field in a multipart body is larger than the limit.

| Member | Value |
| --- | --- |
| `code` | `multipart_field_too_large` |
| `status` | `413` |
| `type` | `https://goldziher.github.io/spikard/errors/multipart-field-too-large` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/multipart-field-too-large",
  "title": "Multipart Field Too Large",
  "status": 413,
  "detail": "A text field in the multipart body is too large",
  "code": "multipart_field_too_large"
}
```

## What to do

Shorten the value, or send it as a file part.

[All problem codes](../errors.md)
