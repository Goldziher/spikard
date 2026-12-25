<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Multipart Part Too Large

A file in a multipart body is larger than the limit.

| Member | Value |
| --- | --- |
| `code` | `multipart_part_too_large` |
| `status` | `413` |
| `type` | `https://goldziher.github.io/spikard/errors/multipart-part-too-large` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/multipart-part-too-large",
  "title": "Multipart Part Too Large",
  "status": 413,
  "detail": "A file in the multipart body is too large",
  "code": "multipart_part_too_large"
}
```

## What to do

Send a smaller file, or split it over several requests.

[All problem codes](../errors.md)
