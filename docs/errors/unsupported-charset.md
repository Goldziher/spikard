<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Unsupported Charset

The character set of the body is not supported.

| Member | Value |
| --- | --- |
| `code` | `unsupported_charset` |
| `status` | `415` |
| `type` | `https://goldziher.github.io/spikard/errors/unsupported-charset` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/unsupported-charset",
  "title": "Unsupported Charset",
  "status": 415,
  "detail": "Unsupported charset 'utf-16' for JSON. Only UTF-8 is supported.",
  "code": "unsupported_charset"
}
```

## What to do

Encode the body as UTF-8 and remove the `charset` parameter or set it to `utf-8`.

[All problem codes](../errors.md)
