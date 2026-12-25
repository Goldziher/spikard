<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Response Validation Failed

The response of the handler does not match its schema.

| Member | Value |
| --- | --- |
| `code` | `response_validation_failed` |
| `status` | `500` |
| `type` | `https://goldziher.github.io/spikard/errors/response-validation-failed` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/response-validation-failed",
  "title": "Response Validation Failed",
  "status": 500,
  "detail": "The response does not match its schema",
  "code": "response_validation_failed"
}
```

## What to do

Look in the log of the server for the location of each failure, then correct the handler or the response schema.

[All problem codes](../errors.md)
