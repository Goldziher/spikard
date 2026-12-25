<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Dependency Resolution Failed

A dependency of the route could not be resolved.

| Member | Value |
| --- | --- |
| `code` | `dependency_error` |
| `status` | `500` |
| `type` | `https://goldziher.github.io/spikard/errors/dependency-error` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/dependency-error",
  "title": "Dependency Resolution Failed",
  "status": 500,
  "detail": "A dependency of the route could not be resolved",
  "code": "dependency_error"
}
```

## What to do

Look in the log of the server for the dependency. It is not registered, its factory failed, or the dependencies form a cycle.

[All problem codes](../errors.md)
