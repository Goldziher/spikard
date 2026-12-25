<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Unsupported Media Type

The route does not accept the content type of the body.

| Member | Value |
| --- | --- |
| `code` | `unsupported_media_type` |
| `status` | `415` |
| `type` | `https://goldziher.github.io/spikard/errors/unsupported-media-type` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/unsupported-media-type",
  "title": "Unsupported Media Type",
  "status": 415,
  "detail": "Unsupported media type",
  "code": "unsupported_media_type"
}
```

## What to do

Set `Content-Type` to a type that the route accepts, for example `application/json`, and encode the body that way.

[All problem codes](../errors.md)
