<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Too Many Multipart Parts

A multipart body has more parts than the limit.

| Member | Value |
| --- | --- |
| `code` | `multipart_too_many_parts` |
| `status` | `413` |
| `type` | `https://goldziher.github.io/spikard/errors/multipart-too-many-parts` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/multipart-too-many-parts",
  "title": "Too Many Multipart Parts",
  "status": 413,
  "detail": "The multipart body has too many parts",
  "code": "multipart_too_many_parts"
}
```

## What to do

Split the upload into several requests.

[All problem codes](../errors.md)
