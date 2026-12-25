<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# JSON-RPC Method Not Found

No JSON-RPC method has the requested name.

| Member | Value |
| --- | --- |
| `code` | `jsonrpc_method_not_found` |
| `status` | `404` |
| `type` | `https://goldziher.github.io/spikard/errors/jsonrpc-method-not-found` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/jsonrpc-method-not-found",
  "title": "JSON-RPC Method Not Found",
  "status": 404,
  "detail": "No method has the name 'user.get'",
  "code": "jsonrpc_method_not_found"
}
```

## What to do

Check the `method` member against the methods that the server registers. Names are case-sensitive.

[All problem codes](../errors.md)
