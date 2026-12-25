<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Internal Server Error

The server failed to process the request.

| Member | Value |
| --- | --- |
| `code` | `internal_server_error` |
| `status` | `500` |
| `type` | `https://goldziher.github.io/spikard/errors/internal-server-error` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/internal-server-error",
  "title": "Internal Server Error",
  "status": 500,
  "detail": "The server failed to process the request",
  "code": "internal_server_error"
}
```

## What to do

Look in the log of the server: the response never contains the cause. The usual cause is an exception that the handler did not catch.

[All problem codes](../errors.md)
