<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Multipart Filename Too Long

A file name in a multipart body is longer than the limit.

| Member | Value |
| --- | --- |
| `code` | `multipart_filename_too_long` |
| `status` | `400` |
| `type` | `https://goldziher.github.io/spikard/errors/multipart-filename-too-long` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/multipart-filename-too-long",
  "title": "Multipart Filename Too Long",
  "status": 400,
  "detail": "A file name in the multipart body is too long",
  "code": "multipart_filename_too_long"
}
```

## What to do

Send a shorter `filename` in the `Content-Disposition` header of the part.

[All problem codes](../errors.md)
