<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Method Not Allowed

The path exists but does not accept this HTTP method.

| Member | Value |
| --- | --- |
| `code` | `method_not_allowed` |
| `status` | `405` |
| `type` | `https://goldziher.github.io/spikard/errors/method-not-allowed` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/method-not-allowed",
  "title": "Method Not Allowed",
  "status": 405,
  "detail": "The path does not accept this method",
  "code": "method_not_allowed"
}
```

## What to do

Use one of the methods in the `Allow` header of the response.

[All problem codes](../errors.md)
