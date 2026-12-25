<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Conflict

The request conflicts with the current state of the resource.

| Member | Value |
| --- | --- |
| `code` | `conflict` |
| `status` | `409` |
| `type` | `https://goldziher.github.io/spikard/errors/conflict` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/conflict",
  "title": "Conflict",
  "status": 409,
  "detail": "The order was changed by another request",
  "code": "conflict"
}
```

## What to do

Read the resource again, apply the change to its current state and send a new request.

[All problem codes](../errors.md)
