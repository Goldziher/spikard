<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Invalid JSON-RPC Request

The body is not a valid JSON-RPC 2.0 request.

| Member | Value |
| --- | --- |
| `code` | `jsonrpc_invalid_request` |
| `status` | `400` |
| `type` | `https://goldziher.github.io/spikard/errors/jsonrpc-invalid-request` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/jsonrpc-invalid-request",
  "title": "Invalid JSON-RPC Request",
  "status": 400,
  "detail": "The body is not a JSON-RPC 2.0 request",
  "code": "jsonrpc_invalid_request"
}
```

## What to do

Send an object with `jsonrpc` set to `"2.0"`, a `method` string and, for a call that expects an answer, an `id`.

[All problem codes](../errors.md)
